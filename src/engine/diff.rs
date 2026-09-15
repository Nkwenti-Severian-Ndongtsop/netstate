use std::collections::HashMap;

use crate::api::groups::GroupDto;
use crate::engine::state::Ledger;
use crate::resources::group::Group;

/// How a group's declared state relates to its live NetBird state.
///
/// v0.2 compares the only API-comparable field (name). Peer-membership
/// comparison arrives in v0.3 once peers can be resolved to IDs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GroupStatus {
    /// Declared and live; nothing to do.
    InSync { name: String },
    /// Declared but not live, and never applied by netstate — normal create.
    DeclaredNew { name: String },
    /// Live but not declared — created outside of git.
    ManualNew { name: String },
    /// Declared and live, but live differs from declared. Peer-membership
    /// comparison in v0.3 constructs this; reserved for now to keep the
    /// classification surface stable.
    #[allow(dead_code)]
    ManualModified { name: String },
    /// Declared, previously applied by netstate, but now missing live — it
    /// was deleted outside of git.
    ManualDeleted { name: String },
}

impl GroupStatus {
    pub fn name(&self) -> &str {
        match self {
            GroupStatus::InSync { name }
            | GroupStatus::DeclaredNew { name }
            | GroupStatus::ManualNew { name }
            | GroupStatus::ManualModified { name }
            | GroupStatus::ManualDeleted { name } => name,
        }
    }

    /// Whether this status represents a change made outside of git.
    pub fn is_manual(&self) -> bool {
        matches!(
            self,
            GroupStatus::ManualNew { .. }
                | GroupStatus::ManualModified { .. }
                | GroupStatus::ManualDeleted { .. }
        )
    }
}

/// Classify every group we care about: declared groups first (in config
/// order), then live-only groups.
pub fn classify_groups(declared: &[Group], live: &[GroupDto], ledger: &Ledger) -> Vec<GroupStatus> {
    let mut result = Vec::new();

    let mut live_by_name: HashMap<&str, &GroupDto> = HashMap::new();
    for group in live {
        live_by_name.insert(&group.name, group);
    }

    for group in declared {
        match live_by_name.remove(group.name.as_str()) {
            Some(_) => result.push(GroupStatus::InSync {
                name: group.name.clone(),
            }),
            None => {
                let key = Ledger::key("group", &group.name);
                let previously_applied = ledger.entry(&key).is_some_and(|e| e.has_applied());
                if previously_applied {
                    result.push(GroupStatus::ManualDeleted {
                        name: group.name.clone(),
                    });
                } else {
                    result.push(GroupStatus::DeclaredNew {
                        name: group.name.clone(),
                    });
                }
            }
        }
    }

    for name in live_by_name.into_keys().map(ToString::to_string) {
        result.push(GroupStatus::ManualNew { name });
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::state::{Decision, Entry, Origin};

    fn declared(names: &[&str]) -> Vec<Group> {
        names
            .iter()
            .map(|n| Group {
                name: n.to_string(),
                description: String::new(),
                peers: vec![],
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

    #[test]
    fn classifies_sync_new_and_manual_new() {
        let ledger = Ledger::default();
        let statuses = classify_groups(&declared(&["prod"]), &live(&["prod", "rogue"]), &ledger);

        assert_eq!(
            statuses,
            vec![
                GroupStatus::InSync {
                    name: "prod".into()
                },
                GroupStatus::ManualNew {
                    name: "rogue".into()
                },
            ]
        );
    }

    #[test]
    fn declared_never_applied_is_declared_new() {
        let statuses = classify_groups(&declared(&["new"]), &live(&[]), &Ledger::default());
        assert_eq!(
            statuses,
            vec![GroupStatus::DeclaredNew { name: "new".into() }]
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

        let statuses = classify_groups(&declared(&["prod"]), &live(&[]), &ledger);
        assert_eq!(
            statuses,
            vec![GroupStatus::ManualDeleted {
                name: "prod".into()
            }]
        );
    }

    #[test]
    fn name_accessor_and_manual_flag() {
        let st = GroupStatus::ManualDeleted { name: "x".into() };
        assert_eq!(st.name(), "x");
        assert!(st.is_manual());
        assert!(!GroupStatus::InSync { name: "x".into() }.is_manual());
    }
}
