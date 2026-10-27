use netstate::api::groups::GroupDto;
use netstate::api::policies::{GroupRef, PolicyDto, PolicyRuleDto};
use netstate::engine::diff::{
    classify_groups, classify_policies, live_policy_spec, policy_specs_equal, ResourceStatus,
};
use netstate::engine::state::{Decision, Entry, Ledger, Origin};
use netstate::resources::group::Group;
use netstate::resources::policy::{
    declared_policy_spec, Policy, PolicyAction, PolicyProtocol, PortRange, Rule,
};
use netstate::resources::{KIND_GROUP, KIND_POLICY};
use std::collections::HashMap;

fn declared(names: &[(&str, &[&str])]) -> Vec<Group> {
    names
        .iter()
        .map(|(n, peers)| Group {
            name: n.to_string(),
            description: String::new(),
            peers: peers.iter().map(|s| s.to_string()).collect(),
            source_file: None,
        })
        .collect()
}

fn live(names: &[&str]) -> Vec<GroupDto> {
    names
        .iter()
        .enumerate()
        .map(|(i, n)| GroupDto {
            id: format!("id-{i}"),
            name: n.to_string(),
        })
        .collect()
}

fn empty_members() -> HashMap<String, Vec<String>> {
    HashMap::new()
}

fn members(entries: &[(&str, &[&str])]) -> HashMap<String, Vec<String>> {
    entries
        .iter()
        .map(|(name, peers)| {
            let mut sorted = peers.iter().map(|s| s.to_string()).collect::<Vec<_>>();
            sorted.sort();
            (name.to_string(), sorted)
        })
        .collect()
}

#[test]
fn classifies_sync_new_and_manual_new() {
    let ledger = Ledger::default();
    let mut members = empty_members();
    members.insert("prod".into(), vec!["web-01".into()]);
    let statuses = classify_groups(
        &declared(&[("prod", &["web-01"])]),
        &live(&["prod", "rogue"]),
        &members,
        &ledger,
    );

    assert_eq!(
        statuses,
        vec![
            ResourceStatus::InSync {
                kind: KIND_GROUP,
                name: "prod".into()
            },
            ResourceStatus::ManualNew {
                kind: KIND_GROUP,
                name: "rogue".into()
            },
        ]
    );
}

#[test]
fn membership_drift_is_manual_modified() {
    let ledger = Ledger::default();
    let statuses = classify_groups(
        &declared(&[("prod", &["web-01", "web-02"])]),
        &live(&["prod"]),
        &members(&[("prod", &["web-02", "web-03"])]),
        &ledger,
    );

    assert_eq!(
        statuses,
        vec![ResourceStatus::ManualModified {
            kind: KIND_GROUP,
            name: "prod".into(),
            declared: vec!["web-01".into(), "web-02".into()],
            live: vec!["web-02".into(), "web-03".into()],
        }]
    );
}

#[test]
fn peer_order_in_config_does_not_affect_sync() {
    let statuses = classify_groups(
        &declared(&[("prod", &["web-02", "web-01"])]),
        &live(&["prod"]),
        &members(&[("prod", &["web-01", "web-02"])]),
        &Ledger::default(),
    );

    assert_eq!(
        statuses,
        vec![ResourceStatus::InSync {
            kind: KIND_GROUP,
            name: "prod".into()
        }]
    );
}

#[test]
fn missing_group_membership_entry_counts_as_empty() {
    let statuses = classify_groups(
        &declared(&[("prod", &[])]),
        &live(&["prod"]),
        &empty_members(),
        &Ledger::default(),
    );

    assert_eq!(
        statuses,
        vec![ResourceStatus::InSync {
            kind: KIND_GROUP,
            name: "prod".into()
        }]
    );
}

#[test]
fn declared_never_applied_is_declared_new() {
    let statuses = classify_groups(
        &declared(&[("new", &[])]),
        &live(&[]),
        &empty_members(),
        &Ledger::default(),
    );
    assert_eq!(
        statuses,
        vec![ResourceStatus::DeclaredNew {
            kind: KIND_GROUP,
            name: "new".into()
        }]
    );
}

#[test]
fn applied_but_missing_live_is_manual_deleted() {
    let mut ledger = Ledger::default();
    ledger.resources.insert(
        Ledger::key("group", "prod"),
        Entry {
            declared_hash: Some("h".into()),
            applied_hash: Some("h".into()),
            origin: Origin::Declared,
            decision: Decision::Applied,
            history: vec![],
        },
    );

    let statuses = classify_groups(
        &declared(&[("prod", &[])]),
        &live(&[]),
        &empty_members(),
        &ledger,
    );
    assert_eq!(
        statuses,
        vec![ResourceStatus::ManualDeleted {
            kind: KIND_GROUP,
            name: "prod".into()
        }]
    );
}

fn rule(name: &str) -> Rule {
    Rule {
        name: name.to_string(),
        description: String::new(),
        enabled: true,
        action: PolicyAction::Accept,
        bidirectional: false,
        protocol: PolicyProtocol::Tcp,
        ports: vec!["443".into()],
        port_ranges: vec![],
        sources: vec!["admins".into()],
        destinations: vec!["prod".into()],
    }
}

fn declared_policy(name: &str, enabled: bool, rules: Vec<Rule>) -> Policy {
    Policy {
        name: name.to_string(),
        description: String::new(),
        enabled,
        rules,
        source_file: None,
        source_posture_checks: vec![],
    }
}

fn live_policy(id: &str, name: &str, enabled: bool, drop: bool, protocol: &str) -> PolicyDto {
    PolicyDto {
        id: id.to_string(),
        name: name.to_string(),
        description: String::new(),
        enabled,
        rules: vec![PolicyRuleDto {
            id: format!("{id}-rule"),
            name: "web".to_string(),
            description: String::new(),
            enabled: true,
            action: if drop { "drop" } else { "accept" }.into(),
            bidirectional: false,
            protocol: protocol.into(),
            ports: vec![],
            port_ranges: vec![PortRange {
                start: 443,
                end: 443,
            }],
            sources: vec![GroupRef {
                id: "g1".into(),
                name: "admins".into(),
            }],
            destinations: vec![GroupRef {
                id: "g2".into(),
                name: "prod".into(),
            }],
        }],
        source_posture_checks: vec![],
    }
}

#[test]
fn classifies_policy_sync_and_manual_new() {
    let statuses = classify_policies(
        &[declared_policy("allow-web", true, vec![rule("web")])],
        &[
            live_policy("p1", "allow-web", true, false, "tcp"),
            live_policy("p2", "rogue-policy", true, false, "all"),
        ],
        None,
        &Ledger::default(),
    );

    assert_eq!(
        statuses,
        vec![
            ResourceStatus::InSync {
                kind: KIND_POLICY,
                name: "allow-web".into()
            },
            ResourceStatus::ManualNew {
                kind: KIND_POLICY,
                name: "rogue-policy".into()
            },
        ]
    );
}

#[test]
fn policy_drift_is_manual_modified() {
    let mut live = live_policy("p1", "allow-web", true, false, "tcp");
    live.enabled = false;
    let statuses = classify_policies(
        &[declared_policy("allow-web", true, vec![rule("web")])],
        &[live],
        None,
        &Ledger::default(),
    );

    match &statuses[0] {
        ResourceStatus::ManualModified {
            kind,
            name,
            declared,
            live,
        } => {
            assert_eq!(*kind, KIND_POLICY);
            assert_eq!(name, "allow-web");
            assert_eq!(declared[0], "enabled: true");
            assert_eq!(live[0], "enabled: false");
            assert!(declared[1].contains("accept"));
            assert!(declared[1].contains("tcp:443"));
        }
        other => panic!("expected ManualModified, got {other:?}"),
    }
}

#[test]
fn declared_policy_not_live_is_declared_new() {
    let statuses = classify_policies(
        &[declared_policy("allow-web", true, vec![rule("web")])],
        &[],
        None,
        &Ledger::default(),
    );
    assert_eq!(
        statuses,
        vec![ResourceStatus::DeclaredNew {
            kind: KIND_POLICY,
            name: "allow-web".into()
        }]
    );
}

#[test]
fn applied_policy_deleted_live_is_manual_deleted() {
    let mut ledger = Ledger::default();
    ledger.resources.insert(
        Ledger::key("policy", "allow-web"),
        Entry {
            declared_hash: Some("h".into()),
            applied_hash: Some("h".into()),
            origin: Origin::Declared,
            decision: Decision::Applied,
            history: vec![],
        },
    );

    let statuses = classify_policies(
        &[declared_policy("allow-web", true, vec![rule("web")])],
        &[],
        None,
        &ledger,
    );
    assert_eq!(
        statuses,
        vec![ResourceStatus::ManualDeleted {
            kind: KIND_POLICY,
            name: "allow-web".into()
        }]
    );
}

#[test]
fn live_single_port_range_and_double_port_string_are_equal() {
    let live = PolicyDto {
        id: "p".into(),
        name: "allow".into(),
        description: String::new(),
        enabled: true,
        rules: vec![PolicyRuleDto {
            id: "r".into(),
            name: "web".into(),
            description: String::new(),
            enabled: true,
            action: "accept".into(),
            bidirectional: true,
            protocol: "tcp".into(),
            ports: vec![],
            port_ranges: vec![PortRange {
                start: 8000,
                end: 8005,
            }],
            sources: vec![GroupRef {
                id: "g1".into(),
                name: "admins".into(),
            }],
            destinations: vec![GroupRef {
                id: "g2".into(),
                name: "prod".into(),
            }],
        }],
        source_posture_checks: vec![],
    };

    let mut r = rule("web");
    r.bidirectional = true;
    r.ports = vec!["8000-8005".into()];

    assert!(policy_specs_equal(
        &declared_policy_spec(&declared_policy("allow", true, vec![r])),
        &live_policy_spec(&live, None)
    ));
}

#[test]
fn action_and_protocol_enums_serialize_expected() {
    assert_eq!(serde_json::to_value(PolicyAction::Drop).unwrap(), "drop");
    assert_eq!(
        serde_json::to_value(PolicyProtocol::NetbirdSsh).unwrap(),
        "netbird-ssh"
    );
}

#[test]
fn name_accessor_and_manual_flag() {
    let st = ResourceStatus::ManualDeleted {
        kind: KIND_GROUP,
        name: "x".into(),
    };
    assert_eq!(st.name(), "x");
    assert_eq!(st.kind(), KIND_GROUP);
    assert!(st.is_manual());
    assert!(!ResourceStatus::InSync {
        kind: KIND_GROUP,
        name: "x".into()
    }
    .is_manual());
}
