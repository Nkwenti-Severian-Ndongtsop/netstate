use netstate::engine::review::review;
use netstate::engine::state::{Decision, Entry, Ledger, Origin, StateStore};
use netstate::errors::NetstateError;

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

    let err = review(&store, &["allow-ssh".to_string()], &[], false, false).unwrap_err();
    assert!(matches!(err, NetstateError::Internal(_)));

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

#[test]
fn review_resolves_kind_qualified_posture_check() {
    let dir = tempfile::TempDir::new().unwrap();
    let store = StateStore::new(dir.path().join("state.json"));
    let mut ledger = Ledger::default();
    ledger.resources.insert(
        Ledger::key("posture_check", "corporate"),
        Entry {
            decision: Decision::Pending,
            ..Entry::new()
        },
    );
    store.save(&ledger).unwrap();

    let report = review(
        &store,
        &[],
        &["posture_check/corporate".to_string()],
        false,
        false,
    )
    .unwrap();
    assert_eq!(report.resolved, 1);

    let reloaded = store.load().unwrap();
    assert_eq!(
        reloaded
            .entry(&Ledger::key("posture_check", "corporate"))
            .unwrap()
            .decision,
        Decision::Discard
    );
}
