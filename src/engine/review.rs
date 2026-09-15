use crate::engine::kinds::{KIND_GROUP, KIND_POLICY};
use crate::engine::state::{now_epoch_secs, Decision, HistoryEvent, Ledger, Origin, StateStore};
use crate::errors::NetstateError;

/// List all pending (awaiting-review) resources in the ledger, as `kind/name`
/// keys.
pub fn list_pending(store: &StateStore) -> Result<Vec<String>, NetstateError> {
    let ledger = store.load()?;
    let mut keys: Vec<String> = ledger
        .resources
        .iter()
        .filter(|(_, e)| e.decision == Decision::Pending)
        .map(|(key, _)| key.clone())
        .collect();
    keys.sort();
    Ok(keys)
}

/// Resolve manual changes in the ledger to `keep` or `discard`.
///
/// Targets may be a bare resource name (`prod`) or a kind-qualified key
/// (`group/prod`, `policy/allow-ssh`). Bare names are resolved across every
/// active kind; an exact single hit is required.
///
/// Explicit targets may be pending, already-kept, or already-discarded manual
/// changes — decisions stay mutable until the next `apply`. Unknown resources
/// and tracked-but-applied (declared, in-sync) resources are rejected.
pub fn review(
    store: &StateStore,
    keep: &[String],
    discard: &[String],
    keep_all: bool,
    discard_all: bool,
) -> Result<ReviewReport, NetstateError> {
    let mut ledger = store.load()?;

    let mut targets: Vec<(String, Decision)> = Vec::new();

    for name in keep {
        let key = resolve_key(&ledger, name)?;
        guard_reviewable(&ledger, &key, name)?;
        targets.push((key, Decision::Keep));
    }
    for name in discard {
        let key = resolve_key(&ledger, name)?;
        guard_reviewable(&ledger, &key, name)?;
        targets.push((key, Decision::Discard));
    }
    let pending_keys: Vec<String> = ledger
        .resources
        .iter()
        .filter(|(_, e)| e.decision == Decision::Pending)
        .map(|(key, _)| key.clone())
        .collect();
    if keep_all {
        for key in &pending_keys {
            targets.push((key.clone(), Decision::Keep));
        }
    }
    if discard_all {
        for key in &pending_keys {
            targets.push((key.clone(), Decision::Discard));
        }
    }

    for (key, decision) in &targets {
        let (kind, name) = split_key(key);
        let entry = ledger.entry_mut_or_default(key);
        entry.decision = *decision;
        entry.origin = Origin::Manual;
        entry.history.push(HistoryEvent {
            at: now_epoch_secs(),
            event: match decision {
                Decision::Keep => "keep".to_string(),
                _ => "discard".to_string(),
            },
            detail: match decision {
                Decision::Keep => format!("keep manual change for {kind} '{name}'"),
                _ => format!("discard manual change for {kind} '{name}'"),
            },
        });
    }

    store.save(&ledger)?;

    let remaining = ledger
        .resources
        .values()
        .filter(|e| e.decision == Decision::Pending)
        .count();

    Ok(ReviewReport {
        resolved: targets.len(),
        remaining,
    })
}

fn split_key(key: &str) -> (&str, &str) {
    key.split_once('/').unwrap_or(("resource", key))
}

/// Resolve a review target (bare name or `kind/name`) to a ledger key.
fn resolve_key(ledger: &Ledger, target: &str) -> Result<String, NetstateError> {
    if let Some((kind, name)) = target.split_once('/') {
        if kind != KIND_GROUP && kind != KIND_POLICY {
            return Err(NetstateError::Internal(format!(
                "unknown resource kind '{kind}' in target '{target}' (use group/ or policy/)"
            )));
        }
        let key = Ledger::key(kind, name);
        if ledger.entry(&key).is_none() {
            return Err(NetstateError::Internal(format!(
                "cannot resolve '{target}': no ledger entry for it"
            )));
        }
        return Ok(key);
    }

    let mut matches: Vec<String> = [KIND_GROUP, KIND_POLICY]
        .iter()
        .map(|kind| Ledger::key(kind, target))
        .filter(|key| ledger.entry(key).is_some())
        .collect();
    match matches.len() {
        0 => Err(NetstateError::Internal(format!(
            "cannot resolve '{target}': no ledger entry for it"
        ))),
        1 => Ok(matches.pop().expect("len checked above")),
        _ => Err(NetstateError::Internal(format!(
            "ambiguous target '{target}': matches {}; use a kind-qualified key \
             like group/{target} or policy/{target}",
            matches.join(", ")
        ))),
    }
}

fn guard_reviewable(ledger: &Ledger, key: &str, target: &str) -> Result<(), NetstateError> {
    match ledger.entry(key) {
        None => Err(NetstateError::Internal(format!(
            "cannot review '{target}': no ledger entry for it"
        ))),
        Some(e) if e.decision == Decision::Applied => Err(NetstateError::Internal(format!(
            "cannot review '{target}': it is tracked as applied, not as a manual change"
        ))),
        Some(_) => Ok(()),
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewReport {
    pub resolved: usize,
    pub remaining: usize,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::state::Entry;

    #[test]
    fn review_resolves_pending_and_keeps_durable() {
        let dir = tempfile::TempDir::new().unwrap();
        let store = StateStore::new(dir.path().join("state.json"));
        let mut ledger = Ledger::default();
        ledger.resources.insert(
            Ledger::key("group", "rogue"),
            Entry {
                decision: Decision::Pending,
                ..Entry::new()
            },
        );
        store.save(&ledger).unwrap();

        let report = review(&store, &[], &["rogue".to_string()], false, false).unwrap();
        assert_eq!(report.resolved, 1);
        assert_eq!(report.remaining, 0);

        let reloaded = store.load().unwrap();
        let entry = reloaded.entry(&Ledger::key("group", "rogue")).unwrap();
        assert_eq!(entry.decision, Decision::Discard);
        assert!(entry.history.iter().any(|h| h.event == "discard"));
    }

    #[test]
    fn review_unknown_resource_is_an_error() {
        let dir = tempfile::TempDir::new().unwrap();
        let store = StateStore::new(dir.path().join("state.json"));
        store.save(&Ledger::default()).unwrap();

        let err = review(&store, &["nope".to_string()], &[], false, false).unwrap_err();
        assert!(matches!(err, NetstateError::Internal(_)));
    }

    #[test]
    fn review_can_redecide_an_already_resolved_entry() {
        let dir = tempfile::TempDir::new().unwrap();
        let store = StateStore::new(dir.path().join("state.json"));
        let mut ledger = Ledger::default();
        ledger.resources.insert(
            Ledger::key("group", "rogue"),
            Entry {
                decision: Decision::Keep,
                origin: Origin::Manual,
                ..Entry::new()
            },
        );
        store.save(&ledger).unwrap();

        let report = review(&store, &[], &["rogue".to_string()], false, false).unwrap();
        assert_eq!(report.resolved, 1);

        let reloaded = store.load().unwrap();
        assert_eq!(
            reloaded
                .entry(&Ledger::key("group", "rogue"))
                .unwrap()
                .decision,
            Decision::Discard
        );
    }

    #[test]
    fn review_rejects_applied_declared_resource() {
        let dir = tempfile::TempDir::new().unwrap();
        let store = StateStore::new(dir.path().join("state.json"));
        let mut ledger = Ledger::default();
        ledger.resources.insert(
            Ledger::key("group", "prod"),
            Entry {
                decision: Decision::Applied,
                origin: Origin::Declared,
                ..Entry::new()
            },
        );
        store.save(&ledger).unwrap();

        let err = review(&store, &["prod".to_string()], &[], false, false).unwrap_err();
        assert!(matches!(err, NetstateError::Internal(_)));
    }

    #[test]
    fn review_policy_bare_name_resolves_across_kinds() {
        let dir = tempfile::TempDir::new().unwrap();
        let store = StateStore::new(dir.path().join("state.json"));
        let mut ledger = Ledger::default();
        ledger.resources.insert(
            Ledger::key("policy", "allow-ssh"),
            Entry {
                decision: Decision::Pending,
                ..Entry::new()
            },
        );
        store.save(&ledger).unwrap();

        let report = review(&store, &["allow-ssh".to_string()], &[], false, false).unwrap();
        assert_eq!(report.resolved, 1);

        let reloaded = store.load().unwrap();
        assert_eq!(
            reloaded
                .entry(&Ledger::key("policy", "allow-ssh"))
                .unwrap()
                .decision,
            Decision::Keep
        );
    }

    #[test]
    fn review_kind_qualified_target_wins_over_ambiguity() {
        let dir = tempfile::TempDir::new().unwrap();
        let store = StateStore::new(dir.path().join("state.json"));
        let mut ledger = Ledger::default();
        ledger.resources.insert(
            Ledger::key("group", "allow-ssh"),
            Entry {
                decision: Decision::Pending,
                ..Entry::new()
            },
        );
        ledger.resources.insert(
            Ledger::key("policy", "allow-ssh"),
            Entry {
                decision: Decision::Pending,
                ..Entry::new()
            },
        );
        store.save(&ledger).unwrap();

        // bare name is ambiguous
        let err = review(&store, &["allow-ssh".to_string()], &[], false, false).unwrap_err();
        assert!(matches!(err, NetstateError::Internal(_)));

        // kind-qualified target resolves
        let report = review(&store, &["policy/allow-ssh".to_string()], &[], false, false).unwrap();
        assert_eq!(report.resolved, 1);
        let reloaded = store.load().unwrap();
        assert_eq!(
            reloaded
                .entry(&Ledger::key("policy", "allow-ssh"))
                .unwrap()
                .decision,
            Decision::Keep
        );
    }

    #[test]
    fn review_unknown_kind_is_an_error() {
        let dir = tempfile::TempDir::new().unwrap();
        let store = StateStore::new(dir.path().join("state.json"));
        store.save(&Ledger::default()).unwrap();

        let err = review(&store, &["peer/x".to_string()], &[], false, false).unwrap_err();
        assert!(matches!(err, NetstateError::Internal(_)));
    }
}
