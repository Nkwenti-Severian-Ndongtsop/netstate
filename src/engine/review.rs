use crate::engine::kinds::KIND_GROUP;
use crate::engine::state::{now_epoch_secs, Decision, HistoryEvent, Ledger, Origin, StateStore};
use crate::errors::NetstateError;

/// List all pending (awaiting-review) resources in the ledger.
pub fn list_pending(store: &StateStore) -> Result<Vec<String>, NetstateError> {
    let ledger = store.load()?;
    Ok(ledger
        .resources
        .iter()
        .filter(|(_, e)| e.decision == Decision::Pending)
        .map(|(key, _)| key.clone())
        .collect())
}

/// Resolve manual changes in the ledger to `keep` or `discard`.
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
        let key = Ledger::key(KIND_GROUP, name);
        match ledger.entry(&key) {
            None => {
                return Err(NetstateError::Internal(format!(
                    "cannot keep '{name}': no ledger entry for it"
                )));
            }
            Some(e) if e.decision == Decision::Applied => {
                return Err(NetstateError::Internal(format!(
                    "cannot keep '{name}': it is tracked as applied, not as a manual change"
                )));
            }
            Some(_) => targets.push((key, Decision::Keep)),
        }
    }
    for name in discard {
        let key = Ledger::key(KIND_GROUP, name);
        match ledger.entry(&key) {
            None => {
                return Err(NetstateError::Internal(format!(
                    "cannot discard '{name}': no ledger entry for it"
                )));
            }
            Some(e) if e.decision == Decision::Applied => {
                return Err(NetstateError::Internal(format!(
                    "cannot discard '{name}': it is tracked as applied, not as a manual change"
                )));
            }
            Some(_) => targets.push((key, Decision::Discard)),
        }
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
}
