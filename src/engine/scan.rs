use std::collections::HashMap;

use crate::api::client::NetBirdClient;
use crate::config::server::ServerConfig;
use crate::config::tool::ToolConfig;
use crate::engine::diff::GroupStatus;
use crate::engine::state::{Decision, Ledger, Origin};
use crate::engine::{dependency, diff, kinds::KIND_GROUP};
use crate::errors::NetstateError;

/// Result of a read-only analysis pass over the live org.
#[derive(Debug)]
pub struct Scan {
    /// Classification of every relevant group (declared first, then live-only).
    pub statuses: Vec<GroupStatus>,
    /// Live group name → API id, for any action that needs the id.
    pub live_by_name: HashMap<String, String>,
    /// Live peer name → API id, for reconciling group membership.
    pub peer_id_by_name: HashMap<String, String>,
}

/// Analyze the live org against declared config and align the ledger.
///
/// This is the shared brain behind both `plan` (read-only report) and
/// `apply` (executes decisions). It:
/// 1. validates declared config and the group→peer dependency graph, fail-fast,
/// 2. fetches live groups and peers (in parallel),
/// 3. verifies every declared peer actually exists in NetBird,
/// 4. classifies drift,
/// 5. stages `pending` decisions for unresolved manual changes and records
///    declared/applied hashes in the ledger.
///
/// The caller decides whether to persist the in-memory ledger afterwards.
pub async fn scan(
    client: &NetBirdClient,
    server: &ServerConfig,
    tool: &ToolConfig,
    ledger: &mut Ledger,
) -> Result<Scan, NetstateError> {
    if !scope_enabled(tool, KIND_GROUP) {
        tracing::info!(
            "group reconciliation is not in scope (add \"group\" to the \
             tool config's resources list to enable it)"
        );
        return Ok(Scan {
            statuses: Vec::new(),
            live_by_name: HashMap::new(),
            peer_id_by_name: HashMap::new(),
        });
    }

    // Fail fast, before any network call, if the declaration is invalid.
    dependency::validate_declarations(server)?;

    let (live_groups, live_peers) = tokio::try_join!(client.list_groups(), client.list_peers())?;

    let live_by_name: HashMap<String, String> = live_groups
        .iter()
        .map(|g| (g.name.clone(), g.id.clone()))
        .collect();

    let peer_id_by_name: HashMap<String, String> = live_peers
        .iter()
        .map(|p| (p.name.clone(), p.id.clone()))
        .collect();

    // Live group membership: group name → sorted member peer names. Built by
    // inverting the per-peer `groups` array from the peers API.
    let mut group_members: HashMap<String, Vec<String>> = HashMap::new();
    for peer in &live_peers {
        for group_ref in &peer.groups {
            group_members
                .entry(group_ref.name.clone())
                .or_default()
                .push(peer.name.clone());
        }
    }
    for members in group_members.values_mut() {
        members.sort();
    }

    // Every declared peer must exist in NetBird: netstate never creates
    // peers, so a missing one is an unreconcilable declaration, not drift.
    let missing: Vec<&str> = server
        .peers
        .iter()
        .filter(|p| !peer_id_by_name.contains_key(&p.name))
        .map(|p| p.name.as_str())
        .collect();
    if !missing.is_empty() {
        return Err(NetstateError::Unreconcilable(format!(
            "declared peer(s) not found in NetBird: {}. \
             netstate never creates peers — install the NetBird agent on \
             those devices (or remove/rename them in the declaration).",
            missing.join(", ")
        )));
    }

    let statuses = diff::classify_groups(&server.groups, &live_groups, &group_members, ledger);
    stage_ledger(server, &statuses, ledger);

    Ok(Scan {
        statuses,
        live_by_name,
        peer_id_by_name,
    })
}

/// Align ledger entries with the current classification without touching the
/// live org. Records declared/applied hashes and stages pending decisions for
/// unresolved manual changes.
fn stage_ledger(server: &ServerConfig, statuses: &[GroupStatus], ledger: &mut Ledger) {
    // Bookkeeping for declared groups: keep declared_hash fresh and record
    // applied state for groups that are confirmed in sync.
    for group in &server.groups {
        let key = Ledger::key(KIND_GROUP, &group.name);
        let hash = crate::engine::state::group_spec_hash(&group.name, &group.peers);
        let entry = ledger.entry_mut_or_default(&key);
        entry.declared_hash = Some(hash.clone());

        let in_sync = statuses
            .iter()
            .any(|s| matches!(s, GroupStatus::InSync { name } if *name == group.name));
        if in_sync {
            entry.applied_hash = Some(hash);
            entry.origin = Origin::Declared;
            entry.decision = Decision::Applied;
        }
    }

    // Stage pending decisions for un-resolved manual changes, appending a
    // history event only when this drift was not already staged.
    for status in statuses {
        if !status.is_manual() {
            continue;
        }
        let key = Ledger::key(KIND_GROUP, status.name());
        let entry = ledger.entry_mut_or_default(&key);
        entry.origin = Origin::Manual;

        let resolved = matches!(entry.decision, Decision::Keep | Decision::Discard);
        if resolved {
            continue;
        }

        let already_pending = entry.decision == Decision::Pending
            && entry
                .history
                .last()
                .is_some_and(|h| h.event == "manual_detected");
        entry.decision = Decision::Pending;
        if !already_pending {
            entry.history.push(crate::engine::state::HistoryEvent {
                at: crate::engine::state::now_epoch_secs(),
                event: "manual_detected".to_string(),
                detail: status_description(status),
            });
        }
    }
}

/// Whether the given resource kind is within the tool's management scope.
fn scope_enabled(tool: &ToolConfig, kind: &str) -> bool {
    !tool.resources.is_empty() && tool.resources.iter().any(|r| r == kind)
}

/// Human description of a manual-drift status, recorded in the ledger.
fn status_description(status: &GroupStatus) -> String {
    match status {
        GroupStatus::ManualNew { name } => format!("group '{name}' created outside git"),
        GroupStatus::ManualModified {
            name,
            declared,
            live,
        } => {
            format!(
                "group '{name}' membership modified outside git \
                 (declared: {}, live: {})",
                display_members(declared),
                display_members(live)
            )
        }
        GroupStatus::ManualDeleted { name } => format!("group '{name}' deleted outside git"),
        GroupStatus::InSync { .. } | GroupStatus::DeclaredNew { .. } => String::new(),
    }
}

/// Compact, readable rendering of a member list for history/plan output.
pub fn display_members(members: &[String]) -> String {
    if members.is_empty() {
        "<none>".to_string()
    } else {
        members.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::tool::{ManualChangesConfig, NetbirdConfig};
    use crate::resources::group::Group;

    fn tool_config(mode: &str) -> ToolConfig {
        ToolConfig {
            manual_changes: ManualChangesConfig {
                mode: mode.to_string(),
            },
            resources: vec![KIND_GROUP.to_string()],
            state_file: None,
            netbird: NetbirdConfig::default(),
        }
    }

    fn group(name: &str) -> Group {
        Group {
            name: name.to_string(),
            description: String::new(),
            peers: vec![],
            source_file: None,
        }
    }

    #[test]
    fn scope_enabled_respects_empty_and_kind() {
        let empty = ToolConfig {
            resources: vec![],
            ..ToolConfig::default()
        };
        assert!(!scope_enabled(&empty, KIND_GROUP));
        assert!(scope_enabled(&tool_config("review"), KIND_GROUP));
    }

    #[test]
    fn stage_ledger_marks_in_sync_and_pending() {
        let server = ServerConfig {
            groups: vec![group("prod")],
            peers: vec![],
        };
        let mut ledger = Ledger::default();

        // prod is in sync (no manual drift), rogue exists only live.
        let statuses = vec![
            GroupStatus::InSync {
                name: "prod".into(),
            },
            GroupStatus::ManualNew {
                name: "rogue".into(),
            },
        ];
        stage_ledger(&server, &statuses, &mut ledger);

        let prod = ledger.entry(&Ledger::key("group", "prod")).unwrap();
        assert_eq!(prod.decision, Decision::Applied);
        assert_eq!(prod.origin, Origin::Declared);
        assert!(prod.applied_hash.is_some());

        let rogue = ledger.entry(&Ledger::key("group", "rogue")).unwrap();
        assert_eq!(rogue.decision, Decision::Pending);
        assert_eq!(rogue.origin, Origin::Manual);
        assert_eq!(rogue.history.len(), 1);
    }

    #[test]
    fn stage_ledger_does_not_restage_resolved_manual() {
        let server = ServerConfig {
            groups: vec![],
            peers: vec![],
        };
        let mut ledger = Ledger::default();
        ledger.resources.insert(
            Ledger::key("group", "rogue"),
            crate::engine::state::Entry {
                decision: Decision::Keep,
                ..crate::engine::state::Entry::new()
            },
        );

        let statuses = vec![GroupStatus::ManualNew {
            name: "rogue".into(),
        }];
        stage_ledger(&server, &statuses, &mut ledger);

        let entry = ledger.entry(&Ledger::key("group", "rogue")).unwrap();
        assert_eq!(entry.decision, Decision::Keep, "keep must not be restaged");
        assert!(entry.history.is_empty());
    }
}
