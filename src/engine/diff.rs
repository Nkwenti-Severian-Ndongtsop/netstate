use std::collections::HashMap;

use crate::api::groups::GroupDto;
use crate::engine::state::Ledger;
use crate::resources::group::Group;

/// How a group's declared state relates to its live NetBird state.
///
/// v0.3 compares declared peer membership against the live member list (from
/// the peers API), so `ManualModified` fires whenever someone edits a group's
/// members in the dashboard.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GroupStatus {
    /// Declared and live, membership matches — nothing to do.
    InSync { name: String },
    /// Declared but not live, and never applied by netstate — normal create.
    DeclaredNew { name: String },
    /// Live but not declared — created outside of git.
    ManualNew { name: String },
    /// Declared and live, but membership differs from the declared list.
    ManualModified {
        name: String,
        /// Declared member peers (sorted).
        declared: Vec<String>,
        /// Live member peers as reported by the peers API (sorted).
        live: Vec<String>,
    },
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
            | GroupStatus::ManualModified { name, .. }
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
///
/// `live_group_members` maps a live group's name to its current member peer
/// names (sorted). A group is "in sync" only when its declared member list
/// matches the live list exactly.
pub fn classify_groups(
    declared: &[Group],
    live: &[GroupDto],
    live_group_members: &HashMap<String, Vec<String>>,
    ledger: &Ledger,
) -> Vec<GroupStatus> {
    let mut result = Vec::new();

    let mut live_by_name: HashMap<&str, &GroupDto> = HashMap::new();
    for group in live {
        live_by_name.insert(&group.name, group);
    }

    for group in declared {
        match live_by_name.remove(group.name.as_str()) {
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
            Some(_) => {
                let declared_members = sorted(&group.peers);
                let live_members = live_group_members
                    .get(&group.name)
                    .cloned()
                    .unwrap_or_default();
                if declared_members == live_members {
                    result.push(GroupStatus::InSync {
                        name: group.name.clone(),
                    });
                } else {
                    result.push(GroupStatus::ManualModified {
                        name: group.name.clone(),
                        declared: declared_members,
                        live: live_members,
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

fn sorted(names: &[String]) -> Vec<String> {
    let mut sorted = names.to_vec();
    sorted.sort();
    sorted
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::state::{Decision, Entry, Origin};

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
            vec![GroupStatus::ManualModified {
                name: "prod".into(),
                declared: vec!["web-01".into(), "web-02".into()],
                live: vec!["web-02".into(), "web-03".into()],
            }]
        );
    }

    #[test]
    fn peer_order_in_config_does_not_affect_sync() {
        let ledger = Ledger::default();
        let statuses = classify_groups(
            &declared(&[("prod", &["web-02", "web-01"])]),
            &live(&["prod"]),
            &members(&[("prod", &["web-01", "web-02"])]),
            &ledger,
        );

        assert_eq!(
            statuses,
            vec![GroupStatus::InSync {
                name: "prod".into()
            }]
        );
    }

    #[test]
    fn missing_group_membership_entry_counts_as_empty() {
        let ledger = Ledger::default();
        let statuses = classify_groups(
            &declared(&[("prod", &[])]),
            &live(&["prod"]),
            &empty_members(),
            &ledger,
        );

        assert_eq!(
            statuses,
            vec![GroupStatus::InSync {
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

        let statuses = classify_groups(
            &declared(&[("prod", &[])]),
            &live(&[]),
            &empty_members(),
            &ledger,
        );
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
        let modified = GroupStatus::ManualModified {
            name: "x".into(),
            declared: vec![],
            live: vec!["p".into()],
        };
        assert!(modified.is_manual());
    }
}
