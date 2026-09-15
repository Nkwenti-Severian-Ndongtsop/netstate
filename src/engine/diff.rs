use std::collections::HashMap;

use crate::api::groups::GroupDto;
use crate::api::policies::PolicyDto;
use crate::engine::state::Ledger;
use crate::resources::group::Group;
use crate::resources::policy::Policy;
use crate::resources::policy::{declared_policy_spec, PolicyAction, PolicyProtocol, PolicySpec};

/// How a declared resource relates to its live NetBird state, uniformly
/// across resource kinds (groups, policies, ...).
///
/// The `kind` tag lets callers render kind-aware output and lets the ledger
/// key on `kind/name` without the engine special-casing each resource type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResourceStatus {
    /// Declared and live, and their specs match — nothing to do.
    InSync { kind: &'static str, name: String },
    /// Declared but not live, and never applied by netstate — normal create.
    DeclaredNew { kind: &'static str, name: String },
    /// Live but not declared — created outside of git.
    ManualNew { kind: &'static str, name: String },
    /// Declared and live, but the live spec differs from the declared one.
    ManualModified {
        kind: &'static str,
        name: String,
        /// Declared spec summary lines (human-readable, deterministic).
        declared: Vec<String>,
        /// Live spec summary lines (human-readable, deterministic).
        live: Vec<String>,
    },
    /// Declared, previously applied by netstate, but now missing live — it
    /// was deleted outside of git.
    ManualDeleted { kind: &'static str, name: String },
}

impl ResourceStatus {
    pub fn name(&self) -> &str {
        match self {
            ResourceStatus::InSync { name, .. }
            | ResourceStatus::DeclaredNew { name, .. }
            | ResourceStatus::ManualNew { name, .. }
            | ResourceStatus::ManualModified { name, .. }
            | ResourceStatus::ManualDeleted { name, .. } => name,
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            ResourceStatus::InSync { kind, .. }
            | ResourceStatus::DeclaredNew { kind, .. }
            | ResourceStatus::ManualNew { kind, .. }
            | ResourceStatus::ManualModified { kind, .. }
            | ResourceStatus::ManualDeleted { kind, .. } => kind,
        }
    }

    /// Whether this status represents a change made outside of git.
    pub fn is_manual(&self) -> bool {
        matches!(
            self,
            ResourceStatus::ManualNew { .. }
                | ResourceStatus::ManualModified { .. }
                | ResourceStatus::ManualDeleted { .. }
        )
    }
}

/// Classify every declared + live group. Declared groups come first (in
/// config order), then live-only groups in API order.
///
/// `live_group_members` maps a live group's name to its current member peer
/// names (sorted). A group is "in sync" only when its declared member list
/// matches the live list exactly.
pub fn classify_groups(
    declared: &[Group],
    live: &[GroupDto],
    live_group_members: &HashMap<String, Vec<String>>,
    ledger: &Ledger,
) -> Vec<ResourceStatus> {
    let mut result = Vec::new();

    let mut live_by_name: HashMap<&str, &GroupDto> = HashMap::new();
    for group in live {
        live_by_name.insert(&group.name, group);
    }

    for group in declared {
        let kind = crate::resources::KIND_GROUP;
        match live_by_name.remove(group.name.as_str()) {
            None => {
                let previously_applied = ledger
                    .entry(&Ledger::key(kind, &group.name))
                    .is_some_and(|e| e.has_applied());
                if previously_applied {
                    result.push(ResourceStatus::ManualDeleted {
                        kind,
                        name: group.name.clone(),
                    });
                } else {
                    result.push(ResourceStatus::DeclaredNew {
                        kind,
                        name: group.name.clone(),
                    });
                }
            }
            Some(_) => {
                let declared_members = sorted(&group.peers);
                let live_members = live_group_members
                    .get(&group.name)
                    .cloned()
                    .unwrap_or_default();
                if declared_members == live_members {
                    result.push(ResourceStatus::InSync {
                        kind,
                        name: group.name.clone(),
                    });
                } else {
                    result.push(ResourceStatus::ManualModified {
                        kind,
                        name: group.name.clone(),
                        declared: declared_members,
                        live: live_members,
                    });
                }
            }
        }
    }

    for name in live_by_name.into_keys().map(ToString::to_string) {
        result.push(ResourceStatus::ManualNew {
            kind: crate::resources::KIND_GROUP,
            name,
        });
    }

    result
}

/// Classify every declared + live policy. Declared policies come first (in
/// config order), then live-only policies in API order.
pub fn classify_policies(
    declared: &[Policy],
    live: &[PolicyDto],
    ledger: &Ledger,
) -> Vec<ResourceStatus> {
    let mut result = Vec::new();

    let mut live_by_name: HashMap<&str, &PolicyDto> = HashMap::new();
    for policy in live {
        live_by_name.insert(&policy.name, policy);
    }

    for policy in declared {
        let kind = crate::resources::KIND_POLICY;
        let declared_spec = declared_policy_spec(policy);
        match live_by_name.remove(policy.name.as_str()) {
            None => {
                let previously_applied = ledger
                    .entry(&Ledger::key(kind, &policy.name))
                    .is_some_and(|e| e.has_applied());
                if previously_applied {
                    result.push(ResourceStatus::ManualDeleted {
                        kind,
                        name: policy.name.clone(),
                    });
                } else {
                    result.push(ResourceStatus::DeclaredNew {
                        kind,
                        name: policy.name.clone(),
                    });
                }
            }
            Some(live_policy) => {
                let live_spec = live_policy_spec(live_policy);
                if policy_specs_equal(&declared_spec, &live_spec) {
                    result.push(ResourceStatus::InSync {
                        kind,
                        name: policy.name.clone(),
                    });
                } else {
                    result.push(ResourceStatus::ManualModified {
                        kind,
                        name: policy.name.clone(),
                        declared: summarize_policy_spec(&declared_spec),
                        live: summarize_policy_spec(&live_spec),
                    });
                }
            }
        }
    }

    for name in live_by_name.into_keys() {
        result.push(ResourceStatus::ManualNew {
            kind: crate::resources::KIND_POLICY,
            name: name.to_string(),
        });
    }

    result
}

/// Compare policy specs, tolerating no noise: rules are compared in order
/// (drop-rule ordering is meaningful), groups as sorted sets, ports by
/// canonical ranges.
pub fn policy_specs_equal(declared: &PolicySpec, live: &PolicySpec) -> bool {
    declared.enabled == live.enabled
        && declared.rules.len() == live.rules.len()
        && declared.rules.iter().zip(&live.rules).all(|(a, b)| a == b)
}

/// Build the canonical spec for a live policy (API DTO). Unknown enum values
/// are treated leniently so exotic dashboard-created rules never panic.
pub fn live_policy_spec(dto: &PolicyDto) -> PolicySpec {
    PolicySpec {
        enabled: dto.enabled,
        rules: dto
            .rules
            .iter()
            .map(|r| crate::resources::policy::RuleSpec {
                name: r.name.clone(),
                enabled: r.enabled,
                action: parse_action(&r.action),
                protocol: parse_protocol(&r.protocol),
                ports: crate::resources::policy::canonical_ports(&r.ports, &r.port_ranges),
                bidirectional: r.bidirectional,
                sources: sorted_group_names(&r.sources),
                destinations: sorted_group_names(&r.destinations),
            })
            .collect(),
    }
}

fn sorted_group_names(groups: &[crate::api::policies::GroupRef]) -> Vec<String> {
    let mut names: Vec<String> = groups.iter().map(|g| g.name.clone()).collect();
    names.sort();
    names
}

fn parse_action(action: &str) -> PolicyAction {
    match action {
        "drop" => PolicyAction::Drop,
        _ => PolicyAction::Accept,
    }
}

fn parse_protocol(protocol: &str) -> PolicyProtocol {
    match protocol {
        "tcp" => PolicyProtocol::Tcp,
        "udp" => PolicyProtocol::Udp,
        "icmp" => PolicyProtocol::Icmp,
        "netbird-ssh" => PolicyProtocol::NetbirdSsh,
        _ => PolicyProtocol::All,
    }
}

/// Human-readable, deterministic summary of a policy spec for plan output.
fn summarize_policy_spec(spec: &PolicySpec) -> Vec<String> {
    let mut out = vec![format!(
        "enabled: {}",
        if spec.enabled { "true" } else { "false" }
    )];
    for rule in &spec.rules {
        let state = if rule.enabled { "" } else { " (disabled) " };
        let ports = if rule.ports.is_empty() {
            String::new()
        } else {
            let joined = rule
                .ports
                .iter()
                .map(|p| {
                    if p.start == p.end {
                        p.start.to_string()
                    } else {
                        format!("{}-{}", p.start, p.end)
                    }
                })
                .collect::<Vec<_>>()
                .join(",");
            format!(":{joined}")
        };
        let direction = if rule.bidirectional { "<->" } else { "->" };
        let protocol = format_protocol(rule.protocol);
        out.push(format!(
            "{}{} {action} {protocol}{ports} {direction} [{src}] [{dst}]",
            rule.name,
            state,
            action = format_action(rule.action),
            src = rule.sources.join(","),
            dst = rule.destinations.join(","),
        ));
    }
    out
}

fn format_action(action: PolicyAction) -> &'static str {
    match action {
        PolicyAction::Accept => "accept",
        PolicyAction::Drop => "drop",
    }
}

fn format_protocol(protocol: PolicyProtocol) -> &'static str {
    match protocol {
        PolicyProtocol::All => "all",
        PolicyProtocol::Tcp => "tcp",
        PolicyProtocol::Udp => "udp",
        PolicyProtocol::Icmp => "icmp",
        PolicyProtocol::NetbirdSsh => "netbird-ssh",
    }
}

fn sorted(names: &[String]) -> Vec<String> {
    let mut sorted = names.to_vec();
    sorted.sort();
    sorted
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::policies::GroupRef;
    use crate::engine::state::{Decision, Entry, Origin};
    use crate::resources::policy::{
        declared_policy_spec, Policy, PolicyAction, PolicyProtocol, PortRange, Rule,
    };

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
                    kind: crate::resources::KIND_GROUP,
                    name: "prod".into()
                },
                ResourceStatus::ManualNew {
                    kind: crate::resources::KIND_GROUP,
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
                kind: crate::resources::KIND_GROUP,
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
                kind: crate::resources::KIND_GROUP,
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
                kind: crate::resources::KIND_GROUP,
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
                kind: crate::resources::KIND_GROUP,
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
                kind: crate::resources::KIND_GROUP,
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
        }
    }

    fn live_policy(id: &str, name: &str, enabled: bool, drop: bool, protocol: &str) -> PolicyDto {
        PolicyDto {
            id: id.to_string(),
            name: name.to_string(),
            description: String::new(),
            enabled,
            rules: vec![crate::api::policies::PolicyRuleDto {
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
            &Ledger::default(),
        );

        assert_eq!(
            statuses,
            vec![
                ResourceStatus::InSync {
                    kind: crate::resources::KIND_POLICY,
                    name: "allow-web".into()
                },
                ResourceStatus::ManualNew {
                    kind: crate::resources::KIND_POLICY,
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
            &Ledger::default(),
        );

        match &statuses[0] {
            ResourceStatus::ManualModified {
                kind,
                name,
                declared,
                live,
            } => {
                assert_eq!(*kind, crate::resources::KIND_POLICY);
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
            &Ledger::default(),
        );
        assert_eq!(
            statuses,
            vec![ResourceStatus::DeclaredNew {
                kind: crate::resources::KIND_POLICY,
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
            &ledger,
        );
        assert_eq!(
            statuses,
            vec![ResourceStatus::ManualDeleted {
                kind: crate::resources::KIND_POLICY,
                name: "allow-web".into()
            }]
        );
    }

    #[test]
    fn live_single_port_range_and_double_port_string_are_equal() {
        // live: ports [] + port_ranges [{start:8000,end:8005}]
        let live = PolicyDto {
            id: "p".into(),
            name: "allow".into(),
            description: String::new(),
            enabled: true,
            rules: vec![crate::api::policies::PolicyRuleDto {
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
        };

        // declared: ports ["8000-8005"], bidirectional true
        let mut r = rule("web");
        r.bidirectional = true;
        r.ports = vec!["8000-8005".into()];

        assert!(policy_specs_equal(
            &declared_policy_spec(&declared_policy("allow", true, vec![r])),
            &live_policy_spec(&live)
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
            kind: crate::resources::KIND_GROUP,
            name: "x".into(),
        };
        assert_eq!(st.name(), "x");
        assert_eq!(st.kind(), crate::resources::KIND_GROUP);
        assert!(st.is_manual());
        assert!(!ResourceStatus::InSync {
            kind: crate::resources::KIND_GROUP,
            name: "x".into()
        }
        .is_manual());
    }
}
