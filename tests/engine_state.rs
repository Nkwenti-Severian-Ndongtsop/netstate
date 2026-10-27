use netstate::engine::state::{
    group_spec_hash, hex_encode, policy_spec_hash, Decision, Entry, HistoryEvent, Ledger, Origin,
    StateStore, STATE_VERSION,
};
use netstate::errors::NetstateError;
use netstate::resources::policy::{
    declared_policy_spec, Policy, PolicyAction, PolicyProtocol, PolicySpec, PortRange, RuleSpec,
};
use sha2::Digest;
use std::path::PathBuf;
use tempfile::TempDir;

#[test]
fn group_spec_hash_is_stable_across_peer_order() {
    let a = group_spec_hash("devs", &["p1".to_string(), "p2".to_string()]);
    let b = group_spec_hash("devs", &["p2".to_string(), "p1".to_string()]);
    assert_eq!(a, b);
    assert_eq!(a.len(), 64);
}

#[test]
fn group_spec_hash_differs_by_name() {
    let a = group_spec_hash("devs", &[]);
    let b = group_spec_hash("ops", &[]);
    assert_ne!(a, b);
}

#[test]
fn group_spec_hash_is_sha256_hex() {
    let h = group_spec_hash("devs", &[]);
    let mut hasher = sha2::Sha256::new();
    hasher.update(serde_json::to_vec(&serde_json::json!({ "name": "devs", "peers": [] })).unwrap());
    assert_eq!(h, hex_encode(&hasher.finalize()));
}

#[test]
fn policy_spec_hash_is_stable_and_sensitive() {
    let mut rule_a = RuleSpec {
        name: "ssh".into(),
        enabled: true,
        action: PolicyAction::Accept,
        protocol: PolicyProtocol::Tcp,
        ports: vec![PortRange { start: 22, end: 22 }],
        bidirectional: false,
        sources: vec!["admins".into()],
        destinations: vec!["prod".into()],
    };
    let spec_a = PolicySpec {
        enabled: true,
        rules: vec![rule_a.clone()],
        source_posture_checks: vec![],
    };
    let h_a = policy_spec_hash(&spec_a);

    rule_a.ports = vec![PortRange {
        start: 2222,
        end: 2222,
    }];
    let spec_b = PolicySpec {
        enabled: true,
        rules: vec![rule_a],
        source_posture_checks: vec![],
    };
    assert_ne!(h_a, policy_spec_hash(&spec_b));
    assert_eq!(h_a.len(), 64);

    let policy: Policy = serde_yaml::from_str(
        "name: p\nrules:\n  - name: ssh\n    action: accept\n    protocol: tcp\n    \
         ports: [\"22\"]\n    sources: [admins]\n    destinations: [prod]\n",
    )
    .unwrap();
    let hash = policy_spec_hash(&declared_policy_spec(&policy));
    assert_eq!(hash.len(), 64);
}

#[test]
fn ledger_roundtrip_via_disk() {
    let dir = TempDir::new().unwrap();
    let store = StateStore::new(dir.path().join("state.json"));

    let mut ledger = Ledger::default();
    let key = Ledger::key("group", "prod");
    ledger.resources.insert(
        key.clone(),
        Entry {
            declared_hash: Some("abc".into()),
            applied_hash: Some("abc".into()),
            origin: Origin::Declared,
            decision: Decision::Applied,
            history: vec![HistoryEvent {
                at: "123".into(),
                event: "apply".into(),
                detail: "created".into(),
            }],
        },
    );

    store.save(&ledger).unwrap();
    let loaded = store.load().unwrap();

    assert_eq!(loaded.version, STATE_VERSION);
    assert_eq!(
        loaded.resources.get(&key).unwrap().declared_hash.as_deref(),
        Some("abc")
    );
    assert_eq!(loaded.resources.len(), 1);
}

#[test]
fn load_missing_ledger_returns_default() {
    let store = StateStore::new(PathBuf::from("/nonexistent/state.json"));
    let ledger = store.load().unwrap();
    assert!(ledger.resources.is_empty());
}

#[test]
fn load_wrong_version_is_an_error() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("state.json");
    std::fs::write(&path, r#"{"version":99,"resources":{}}"#).unwrap();

    let store = StateStore::new(path);
    let err = store.load().unwrap_err();
    assert!(matches!(err, NetstateError::Internal(_)));
}
