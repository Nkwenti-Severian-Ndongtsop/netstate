use std::collections::HashMap;

use crate::api::setup_keys::SetupKeyDto;
use crate::engine::state::Ledger;
use crate::resources::setup_key::{declared_setup_key_spec, SetupKey, SetupKeySpec};

use super::ResourceStatus;

/// Classify every declared + live setup key.
///
/// Only mutable fields are compared: `revoked` and the auto-assigned groups.
/// Create-only fields (`type`, `expires_in`, `usage_limit`, `ephemeral`,
/// `allow_extra_dns_labels`) are applied at creation and are not drift.
pub fn classify_setup_keys(
    declared: &[SetupKey],
    live: &[SetupKeyDto],
    group_names_by_id: &HashMap<String, String>,
    ledger: &Ledger,
) -> Vec<ResourceStatus> {
    let kind = crate::resources::KIND_SETUP_KEY;
    let mut result = Vec::new();

    let mut live_by_name: HashMap<&str, &SetupKeyDto> = HashMap::new();
    for key in live {
        live_by_name.insert(&key.name, key);
    }

    for key in declared {
        match live_by_name.remove(key.name.as_str()) {
            None => {
                let previously_applied = ledger
                    .entry(&Ledger::key(kind, &key.name))
                    .is_some_and(|e| e.has_applied());
                if previously_applied {
                    tracing::debug!(
                        setup_key = %key.name,
                        "classified manual_deleted (declared + previously applied, missing live)"
                    );
                    result.push(ResourceStatus::ManualDeleted {
                        kind,
                        name: key.name.clone(),
                    });
                } else {
                    tracing::debug!(setup_key = %key.name, "classified declared_new");
                    result.push(ResourceStatus::DeclaredNew {
                        kind,
                        name: key.name.clone(),
                    });
                }
            }
            Some(live_key) => {
                let declared_spec = declared_setup_key_spec(key);
                let live_spec = live_setup_key_spec(live_key, group_names_by_id);
                if declared_spec == live_spec {
                    tracing::debug!(setup_key = %key.name, "classified in_sync");
                    result.push(ResourceStatus::InSync {
                        kind,
                        name: key.name.clone(),
                    });
                } else {
                    tracing::debug!(
                        setup_key = %key.name,
                        "classified manual_modified (revocation or auto-groups differ)"
                    );
                    result.push(ResourceStatus::ManualModified {
                        kind,
                        name: key.name.clone(),
                        declared: summarize_setup_key_spec(&declared_spec),
                        live: summarize_setup_key_spec(&live_spec),
                    });
                }
            }
        }
    }

    for name in live_by_name.into_keys().map(ToString::to_string) {
        tracing::debug!(setup_key = %name, "classified manual_new (live but not declared)");
        result.push(ResourceStatus::ManualNew { kind, name });
    }

    result
}

pub fn live_setup_key_spec(
    dto: &SetupKeyDto,
    group_names_by_id: &HashMap<String, String>,
) -> SetupKeySpec {
    let mut auto_groups: Vec<String> = dto
        .auto_groups
        .iter()
        .map(|id| {
            group_names_by_id
                .get(id)
                .cloned()
                .unwrap_or_else(|| id.clone())
        })
        .collect();
    auto_groups.sort();
    SetupKeySpec {
        revoked: dto.revoked,
        auto_groups,
    }
}

pub fn summarize_setup_key_spec(spec: &SetupKeySpec) -> Vec<String> {
    vec![
        format!("revoked: {}", spec.revoked),
        format!(
            "auto_groups: {}",
            if spec.auto_groups.is_empty() {
                "<none>".to_string()
            } else {
                spec.auto_groups.join(",")
            }
        ),
    ]
}
