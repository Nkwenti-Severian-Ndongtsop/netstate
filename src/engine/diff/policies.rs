use std::collections::HashMap;

use crate::api::policies::PolicyDto;
use crate::engine::state::Ledger;
use crate::resources::policy::{
    declared_policy_spec, Policy, PolicyAction, PolicyProtocol, PolicySpec,
};

use super::ResourceStatus;

/// Classify every declared + live policy. Declared policies come first (in
/// config order), then live-only policies in API order.
///
/// `posture_check_names_by_id` is `Some` only when posture checks are in the
/// tool's managed scope. When they are out of scope, the field is ignored for
/// drift detection so an unmanaged posture check never shows up as policy
/// drift, and updates preserve the live references.
pub fn classify_policies(
    declared: &[Policy],
    live: &[PolicyDto],
    posture_check_names_by_id: Option<&HashMap<String, String>>,
    ledger: &Ledger,
) -> Vec<ResourceStatus> {
    let mut result = Vec::new();

    let mut live_by_name: HashMap<&str, &PolicyDto> = HashMap::new();
    for policy in live {
        live_by_name.insert(&policy.name, policy);
    }

    for policy in declared {
        let kind = crate::resources::KIND_POLICY;
        let mut declared_spec = declared_policy_spec(policy);
        if posture_check_names_by_id.is_none() {
            declared_spec.source_posture_checks.clear();
        }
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
                let live_spec = live_policy_spec(live_policy, posture_check_names_by_id);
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
        && declared.source_posture_checks == live.source_posture_checks
        && declared.rules.len() == live.rules.len()
        && declared.rules.iter().zip(&live.rules).all(|(a, b)| a == b)
}

/// Build the canonical spec for a live policy (API DTO). Unknown enum values
/// are treated leniently so exotic dashboard-created rules never panic.
pub fn live_policy_spec(
    dto: &PolicyDto,
    posture_check_names_by_id: Option<&HashMap<String, String>>,
) -> PolicySpec {
    let mut source_posture_checks: Vec<String> = match posture_check_names_by_id {
        Some(names) => dto
            .source_posture_checks
            .iter()
            .map(|id| names.get(id).cloned().unwrap_or_else(|| id.clone()))
            .collect(),
        None => Vec::new(),
    };
    source_posture_checks.sort();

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
        source_posture_checks,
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
    if !spec.source_posture_checks.is_empty() {
        out.push(format!(
            "posture checks: {}",
            spec.source_posture_checks.join(", ")
        ));
    }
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
