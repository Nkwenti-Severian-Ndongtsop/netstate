use netstate::config::server::ServerConfig;
use netstate::config::tool::{ManualChangesConfig, NetbirdConfig, ToolConfig};
use netstate::engine::diff::ResourceStatus;
use netstate::engine::kinds::{KIND_GROUP, KIND_POLICY};
use netstate::engine::scan::{scope_enabled, stage_ledger};
use netstate::engine::state::{Decision, Entry, Ledger, Origin};
use netstate::resources::group::Group;

fn tool_config(mode: &str) -> ToolConfig {
    ToolConfig {
        manual_changes: ManualChangesConfig {
            mode: mode.to_string(),
        },
        resources: vec![KIND_GROUP.to_string()],
        state_file: None,
        netbird: NetbirdConfig::default(),
        notifications: Default::default(),
    }
}

fn group(name: &str) -> Group {
    Group {
        name: name.to_string(),
        description: String::new(),
        peers: vec![],
        source_file: None,
    }
}

#[test]
fn scope_enabled_respects_empty_and_kind() {
    let empty = ToolConfig {
        resources: vec![],
        ..ToolConfig::default()
    };
    assert!(!scope_enabled(&empty, KIND_GROUP));
    assert!(!scope_enabled(&empty, KIND_POLICY));
    assert!(scope_enabled(&tool_config("review"), KIND_GROUP));
}

#[test]
fn stage_ledger_marks_in_sync_and_pending() {
    let server = ServerConfig {
        groups: vec![group("prod")],
        peers: vec![],
        policies: vec![],
        posture_checks: vec![],
        networks: vec![],
        nameserver_groups: vec![],
        dns_settings: None,
        setup_keys: vec![],
    };
    let mut ledger = Ledger::default();

    let statuses = vec![
        ResourceStatus::InSync {
            kind: KIND_GROUP,
            name: "prod".into(),
        },
        ResourceStatus::ManualNew {
            kind: KIND_GROUP,
            name: "rogue".into(),
        },
    ];
    let new_pending = stage_ledger(&server, &statuses, &mut ledger);

    let prod = ledger.entry(&Ledger::key("group", "prod")).unwrap();
    assert_eq!(prod.decision, Decision::Applied);
    assert_eq!(prod.origin, Origin::Declared);
    assert!(prod.applied_hash.is_some());

    let rogue = ledger.entry(&Ledger::key("group", "rogue")).unwrap();
    assert_eq!(rogue.decision, Decision::Pending);
    assert_eq!(rogue.origin, Origin::Manual);
    assert_eq!(rogue.history.len(), 1);

    // Exactly the manual-new group is reported as newly staged.
    assert_eq!(new_pending.len(), 1);
    assert_eq!(new_pending[0].kind, KIND_GROUP);
    assert_eq!(new_pending[0].name, "rogue");
    assert!(new_pending[0]
        .detail
        .contains("created outside the config file"));
}

#[test]
fn stage_ledger_does_not_restage_resolved_manual() {
    let server = ServerConfig {
        groups: vec![],
        peers: vec![],
        policies: vec![],
        posture_checks: vec![],
        networks: vec![],
        nameserver_groups: vec![],
        dns_settings: None,
        setup_keys: vec![],
    };
    let mut ledger = Ledger::default();
    ledger.resources.insert(
        Ledger::key("group", "rogue"),
        Entry {
            decision: Decision::Keep,
            ..Entry::new()
        },
    );

    let statuses = vec![ResourceStatus::ManualNew {
        kind: KIND_GROUP,
        name: "rogue".into(),
    }];
    let new_pending = stage_ledger(&server, &statuses, &mut ledger);

    let entry = ledger.entry(&Ledger::key("group", "rogue")).unwrap();
    assert_eq!(entry.decision, Decision::Keep, "keep must not be restaged");
    assert!(entry.history.is_empty());
    assert!(
        new_pending.is_empty(),
        "a keep-resolved change is never re-notified"
    );
}

#[test]
fn stage_ledger_reports_pending_change_only_once() {
    let server = ServerConfig {
        groups: vec![],
        peers: vec![],
        policies: vec![],
        posture_checks: vec![],
        networks: vec![],
        nameserver_groups: vec![],
        dns_settings: None,
        setup_keys: vec![],
    };
    let mut ledger = Ledger::default();
    let statuses = vec![ResourceStatus::ManualNew {
        kind: KIND_GROUP,
        name: "rogue".into(),
    }];

    // First stage: reported as new pending.
    let first = stage_ledger(&server, &statuses, &mut ledger);
    assert_eq!(first.len(), 1);

    // Second stage (same drift, still unresolved): not reported again — the
    // dedup signal that prevents notifying on every run.
    let second = stage_ledger(&server, &statuses, &mut ledger);
    assert!(
        second.is_empty(),
        "already-staged pending drift must not re-notify"
    );

    let entry = ledger.entry(&Ledger::key("group", "rogue")).unwrap();
    assert_eq!(entry.history.len(), 1, "one manual_detected event only");
}
