use std::collections::HashMap;

use crate::api::posture_checks::PostureCheckDto;
use crate::engine::state::Ledger;
use crate::resources::posture_check::PostureCheck;

use super::ResourceStatus;

/// Classify every declared + live posture check. Declared checks come first
/// (in config order), then live-only checks in API order.
pub fn classify_posture_checks(
    declared: &[PostureCheck],
    live: &[PostureCheckDto],
    ledger: &Ledger,
) -> Vec<ResourceStatus> {
    let kind = crate::resources::KIND_POSTURE_CHECK;
    let mut result = Vec::new();

    let mut live_by_name: HashMap<&str, &PostureCheckDto> = HashMap::new();
    for check in live {
        live_by_name.insert(&check.name, check);
    }

    for check in declared {
        match live_by_name.remove(check.name.as_str()) {
            None => {
                let previously_applied = ledger
                    .entry(&Ledger::key(kind, &check.name))
                    .is_some_and(|e| e.has_applied());
                if previously_applied {
                    tracing::debug!(
                        posture_check = %check.name,
                        "classified manual_deleted (declared + previously applied, missing live)"
                    );
                    result.push(ResourceStatus::ManualDeleted {
                        kind,
                        name: check.name.clone(),
                    });
                } else {
                    tracing::debug!(posture_check = %check.name, "classified declared_new");
                    result.push(ResourceStatus::DeclaredNew {
                        kind,
                        name: check.name.clone(),
                    });
                }
            }
            Some(live_check) => {
                if check.checks.canonicalized() == live_check.checks.canonicalized() {
                    tracing::debug!(posture_check = %check.name, "classified in_sync");
                    result.push(ResourceStatus::InSync {
                        kind,
                        name: check.name.clone(),
                    });
                } else {
                    tracing::debug!(
                        posture_check = %check.name,
                        "classified manual_modified (declared checks differ from live)"
                    );
                    result.push(ResourceStatus::ManualModified {
                        kind,
                        name: check.name.clone(),
                        declared: check.checks.summary(),
                        live: live_check.checks.summary(),
                    });
                }
            }
        }
    }

    for name in live_by_name.into_keys().map(ToString::to_string) {
        tracing::debug!(posture_check = %name, "classified manual_new (live but not declared)");
        result.push(ResourceStatus::ManualNew { kind, name });
    }

    result
}
