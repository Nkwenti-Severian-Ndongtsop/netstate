use crate::engine::kinds::{KIND_GROUP, KIND_POLICY, KIND_POSTURE_CHECK};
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
///
/// A target is kind-qualified only when its prefix before the first `/` is a
/// known kind (`group`/`policy`). Otherwise the whole string is treated as a
/// bare name — which may itself contain `/`, since NetBird allows it (e.g. a
/// group named `a/b` is addressed as `group/a/b` or, when unambiguous, as the
/// bare name `a/b`).
fn resolve_key(ledger: &Ledger, target: &str) -> Result<String, NetstateError> {
    if let Some((kind, name)) = target.split_once('/') {
        if kind == KIND_GROUP || kind == KIND_POLICY || kind == KIND_POSTURE_CHECK {
            let key = Ledger::key(kind, name);
            if ledger.entry(&key).is_none() {
                return Err(NetstateError::Internal(format!(
                    "cannot resolve '{target}': no ledger entry for it"
                )));
            }
            return Ok(key);
        }
    }

    let mut matches: Vec<String> = [KIND_GROUP, KIND_POLICY, KIND_POSTURE_CHECK]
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
