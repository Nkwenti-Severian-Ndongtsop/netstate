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
    /// Live but not declared — created outside the config file.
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
    /// was deleted outside the config file.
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

    /// Whether this status represents a change made outside the config file.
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
                    tracing::debug!(
                        group = %group.name,
                        "classified manual_deleted (declared + previously applied, missing live)"
                    );
                    result.push(ResourceStatus::ManualDeleted {
                        kind,
                        name: group.name.clone(),
                    });
                } else {
                    tracing::debug!(group = %group.name, "classified declared_new");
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
                    tracing::debug!(group = %group.name, "classified in_sync");
                    result.push(ResourceStatus::InSync {
                        kind,
                        name: group.name.clone(),
                    });
                } else {
                    tracing::debug!(
                        group = %group.name,
                        declared = %declared_members.join(", "),
                        live = %live_members.join(", "),
                        "classified manual_modified (declared membership differs from live)"
                    );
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
        tracing::debug!(group = %name, "classified manual_new (live but not declared)");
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
                    tracing::debug!(
                        policy = %policy.name,
                        "classified manual_deleted (declared + previously applied, missing live)"
                    );
                    result.push(ResourceStatus::ManualDeleted {
                        kind,
                        name: policy.name.clone(),
                    });
                } else {
                    tracing::debug!(policy = %policy.name, "classified declared_new");
                    result.push(ResourceStatus::DeclaredNew {
                        kind,
                        name: policy.name.clone(),
                    });
                }
            }
            Some(live_policy) => {
                let live_spec = live_policy_spec(live_policy);
                if policy_specs_equal(&declared_spec, &live_spec) {
                    tracing::debug!(policy = %policy.name, "classified in_sync");
                    result.push(ResourceStatus::InSync {
                        kind,
                        name: policy.name.clone(),
                    });
                } else {
                    tracing::debug!(
                        policy = %policy.name,
                        "classified manual_modified (declared spec differs from live)"
                    );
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
        tracing::debug!(policy = %name, "classified manual_new (live but not declared)");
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
