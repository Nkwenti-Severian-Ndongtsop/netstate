use std::collections::HashMap;

use crate::api::nameserver_groups::NameserverGroupDto;
use crate::engine::state::Ledger;
use crate::resources::nameserver_group::{
    declared_nameserver_group_spec, nameserver_group_spec, NameserverGroup, NameserverGroupSpec,
};

use super::ResourceStatus;

/// Classify every declared + live nameserver group. Declared groups come
/// first (in config order), then live-only groups in API order.
pub fn classify_nameserver_groups(
    declared: &[NameserverGroup],
    live: &[NameserverGroupDto],
    group_names_by_id: &HashMap<String, String>,
    ledger: &Ledger,
) -> Vec<ResourceStatus> {
    let kind = crate::resources::KIND_NAMESERVER_GROUP;
    let mut result = Vec::new();

    let mut live_by_name: HashMap<&str, &NameserverGroupDto> = HashMap::new();
    for group in live {
        live_by_name.insert(&group.name, group);
    }

    for group in declared {
        match live_by_name.remove(group.name.as_str()) {
            None => {
                let previously_applied = ledger
                    .entry(&Ledger::key(kind, &group.name))
                    .is_some_and(|e| e.has_applied());
                if previously_applied {
                    tracing::debug!(
                        nameserver_group = %group.name,
                        "classified manual_deleted (declared + previously applied, missing live)"
                    );
                    result.push(ResourceStatus::ManualDeleted {
                        kind,
                        name: group.name.clone(),
                    });
                } else {
                    tracing::debug!(nameserver_group = %group.name, "classified declared_new");
                    result.push(ResourceStatus::DeclaredNew {
                        kind,
                        name: group.name.clone(),
                    });
                }
            }
            Some(live_group) => {
                let declared_spec = declared_nameserver_group_spec(group);
                let live_spec = live_nameserver_group_spec(live_group, group_names_by_id);
                if declared_spec == live_spec {
                    tracing::debug!(nameserver_group = %group.name, "classified in_sync");
                    result.push(ResourceStatus::InSync {
                        kind,
                        name: group.name.clone(),
                    });
                } else {
                    tracing::debug!(
                        nameserver_group = %group.name,
                        "classified manual_modified (declared spec differs from live)"
                    );
                    result.push(ResourceStatus::ManualModified {
                        kind,
                        name: group.name.clone(),
                        declared: summarize_nameserver_group_spec(&declared_spec),
                        live: summarize_nameserver_group_spec(&live_spec),
                    });
                }
            }
        }
    }

    for name in live_by_name.into_keys().map(ToString::to_string) {
        tracing::debug!(nameserver_group = %name, "classified manual_new (live but not declared)");
        result.push(ResourceStatus::ManualNew { kind, name });
    }

    result
}

/// Build the canonical spec for a live nameserver group.
pub fn live_nameserver_group_spec(
    dto: &NameserverGroupDto,
    group_names_by_id: &HashMap<String, String>,
) -> NameserverGroupSpec {
    let groups: Vec<String> = dto
        .groups
        .iter()
        .map(|id| {
            group_names_by_id
                .get(id)
                .cloned()
                .unwrap_or_else(|| id.clone())
        })
        .collect();

    nameserver_group_spec(
        &dto.description,
        &dto.nameservers,
        dto.enabled,
        &groups,
        dto.primary,
        &dto.domains,
        dto.search_domains_enabled,
    )
}

/// Human-readable, deterministic summary of a nameserver group spec.
pub fn summarize_nameserver_group_spec(spec: &NameserverGroupSpec) -> Vec<String> {
    let mut out = vec![
        format!("enabled: {}", if spec.enabled { "true" } else { "false" }),
        format!(
            "nameservers: {}",
            spec.nameservers
                .iter()
                .map(|ns| format!("{}:{}", ns.ip, ns.port))
                .collect::<Vec<_>>()
                .join(",")
        ),
        format!("groups: {}", spec.groups.join(",")),
    ];
    if spec.primary {
        out.push("primary".to_string());
    } else {
        out.push(format!("domains: {}", spec.domains.join(",")));
    }
    if !spec.description.is_empty() {
        out.push(format!("description: {}", spec.description));
    }
    out
}
