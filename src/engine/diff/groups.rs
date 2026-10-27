use std::collections::HashMap;

use crate::api::groups::GroupDto;
use crate::engine::state::Ledger;
use crate::resources::group::Group;

use super::{sorted, ResourceStatus};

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
