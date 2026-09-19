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
    stage_ledger(&server, &statuses, &mut ledger);

    let prod = ledger.entry(&Ledger::key("group", "prod")).unwrap();
    assert_eq!(prod.decision, Decision::Applied);
    assert_eq!(prod.origin, Origin::Declared);
    assert!(prod.applied_hash.is_some());

    let rogue = ledger.entry(&Ledger::key("group", "rogue")).unwrap();
    assert_eq!(rogue.decision, Decision::Pending);
    assert_eq!(rogue.origin, Origin::Manual);
    assert_eq!(rogue.history.len(), 1);
}

#[test]
fn stage_ledger_does_not_restage_resolved_manual() {
    let server = ServerConfig {
        groups: vec![],
        peers: vec![],
        policies: vec![],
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
    stage_ledger(&server, &statuses, &mut ledger);

    let entry = ledger.entry(&Ledger::key("group", "rogue")).unwrap();
    assert_eq!(entry.decision, Decision::Keep, "keep must not be restaged");
    assert!(entry.history.is_empty());
}
