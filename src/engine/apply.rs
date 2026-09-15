use crate::api::client::NetBirdClient;
use crate::api::groups::GroupRequest;
use crate::config::server::ServerConfig;
use crate::config::tool::{ManualChangeMode, ToolConfig};
use crate::engine::diff::GroupStatus;
use crate::engine::kinds::KIND_GROUP;
use crate::engine::scan::{self, Scan};
use crate::engine::state::{
    group_spec_hash, now_epoch_secs, Decision, HistoryEvent, Ledger, Origin,
};
use crate::errors::NetstateError;

/// What `apply` intended to do (or did) to a declared/live resource.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Created { name: String },
    Unchanged { name: String },
    Deleted { name: String },
    Restored { name: String },
    KeptManual { name: String },
    SkippedPending { name: String },
}

/// Human-readable summary of what an `apply` run did.
#[derive(Debug, Clone, Default)]
pub struct ApplyReport {
    changes: Vec<Change>,
}

impl ApplyReport {
    pub fn changes(&self) -> &[Change] {
        &self.changes
    }

    /// Number of resources created or restored by this run.
    pub fn added(&self) -> usize {
        self.changes
            .iter()
            .filter(|c| matches!(c, Change::Created { .. } | Change::Restored { .. }))
            .count()
    }

    /// Number of resources deleted by this run.
    pub fn deleted(&self) -> usize {
        self.changes
            .iter()
            .filter(|c| matches!(c, Change::Deleted { .. }))
            .count()
    }

    /// Number of resources skipped because they await review.
    pub fn pending(&self) -> usize {
        self.changes
            .iter()
            .filter(|c| matches!(c, Change::SkippedPending { .. }))
            .count()
    }

    /// Number of manual changes accepted via a `keep` decision.
    pub fn kept(&self) -> usize {
        self.changes
            .iter()
            .filter(|c| matches!(c, Change::KeptManual { .. }))
            .count()
    }

    /// Number of resources confirmed in sync (untouched).
    pub fn nochange(&self) -> usize {
        self.changes
            .iter()
            .filter(|c| matches!(c, Change::Unchanged { .. }))
            .count()
    }
}

/// Apply the declared state for groups, honoring per-resource decisions and
/// the configured `manualChanges.mode`.
pub async fn apply(
    client: &NetBirdClient,
    server: &ServerConfig,
    tool: &ToolConfig,
    ledger: &mut Ledger,
) -> Result<ApplyReport, NetstateError> {
    let scan = scan::scan(client, server, tool, ledger).await?;
    let mode = tool.manual_change_mode();
    let mut report = ApplyReport::default();

    for status in &scan.statuses {
        let key = Ledger::key(KIND_GROUP, status.name());
        let decision = ledger
            .entry(&key)
            .map(|e| e.decision)
            .unwrap_or(Decision::Pending);

        match status {
            GroupStatus::InSync { name } => {
                report
                    .changes
                    .push(Change::Unchanged { name: name.clone() });
            }
            GroupStatus::DeclaredNew { name } => {
                let member_ids = membership_ids(server, &scan, name)?;
                create_group(client, server, name, member_ids, ledger).await?;
                report.changes.push(Change::Created { name: name.clone() });
            }
            GroupStatus::ManualNew { name } => match resolve_manual_new(mode, decision) {
                ResolvedAction::StdDelete => {
                    if let Some(id) = scan.live_by_name.get(name) {
                        client.delete_group(id).await?;
                        record_deleted(ledger, name);
                        report.changes.push(Change::Deleted { name: name.clone() });
                    }
                }
                ResolvedAction::None => {
                    report
                        .changes
                        .push(Change::KeptManual { name: name.clone() });
                }
                ResolvedAction::Skip => {
                    report
                        .changes
                        .push(Change::SkippedPending { name: name.clone() });
                }
                ResolvedAction::StdRestore => {
                    report.changes.push(Change::Restored { name: name.clone() });
                }
            },
            GroupStatus::ManualModified { name, .. } => {
                match resolve_manual_modified(mode, decision) {
                    ResolvedAction::StdRestore => {
                        restore_group_membership(client, server, &scan, name, ledger).await?;
                        report.changes.push(Change::Restored { name: name.clone() });
                    }
                    ResolvedAction::None => {
                        report
                            .changes
                            .push(Change::KeptManual { name: name.clone() });
                    }
                    ResolvedAction::Skip => {
                        report
                            .changes
                            .push(Change::SkippedPending { name: name.clone() });
                    }
                    ResolvedAction::StdDelete => {
                        report.changes.push(Change::Deleted { name: name.clone() });
                    }
                }
            }
            GroupStatus::ManualDeleted { name } => match resolve_manual_deleted(mode, decision) {
                ResolvedAction::StdRestore => {
                    let member_ids = membership_ids(server, &scan, name)?;
                    create_group(client, server, name, member_ids, ledger).await?;
                    report.changes.push(Change::Restored { name: name.clone() });
                }
                ResolvedAction::None => {
                    report
                        .changes
                        .push(Change::KeptManual { name: name.clone() });
                }
                ResolvedAction::Skip => {
                    report
                        .changes
                        .push(Change::SkippedPending { name: name.clone() });
                }
                ResolvedAction::StdDelete => {
                    report.changes.push(Change::Deleted { name: name.clone() });
                }
            },
        }
    }

    Ok(report)
}

/// Non-API choices the apply engine can make for a status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResolvedAction {
    /// Do something concrete: delete a manual-new group, restore declared.
    StdDelete,
    StdRestore,
    /// Leave the live state alone (keep-accepted, or nothing to do).
    None,
    /// Leave the live state alone until a human reviews it.
    Skip,
}

fn resolve_manual_new(mode: ManualChangeMode, decision: Decision) -> ResolvedAction {
    match (mode, decision) {
        (ManualChangeMode::Reject, _) => ResolvedAction::StdDelete,
        (_, Decision::Discard) => ResolvedAction::StdDelete,
        (_, Decision::Keep) => ResolvedAction::None,
        _ => ResolvedAction::Skip,
    }
}

fn resolve_manual_modified(mode: ManualChangeMode, decision: Decision) -> ResolvedAction {
    match (mode, decision) {
        (ManualChangeMode::Reject, _) => ResolvedAction::StdRestore,
        (_, Decision::Discard) => ResolvedAction::StdRestore,
        (_, Decision::Keep) => ResolvedAction::None,
        _ => ResolvedAction::Skip,
    }
}

fn resolve_manual_deleted(mode: ManualChangeMode, decision: Decision) -> ResolvedAction {
    match (mode, decision) {
        (ManualChangeMode::Reject, _) => ResolvedAction::StdRestore,
        (_, Decision::Discard) => ResolvedAction::StdRestore,
        (_, Decision::Keep) => ResolvedAction::None,
        _ => ResolvedAction::Skip,
    }
}

/// Map a declared group's member peers to their live API ids.
///
/// Every name must have passed the peer-existence check in `scan`, so a
/// missing id here is a bug, not a user error.
fn membership_ids(
    server: &ServerConfig,
    scan: &Scan,
    name: &str,
) -> Result<Vec<String>, NetstateError> {
    let group = server
        .groups
        .iter()
        .find(|g| g.name == name)
        .ok_or_else(|| {
            NetstateError::Internal(format!("declared group '{name}' vanished during apply"))
        })?;

    group
        .peers
        .iter()
        .map(|peer| {
            scan.peer_id_by_name.get(peer).cloned().ok_or_else(|| {
                NetstateError::Internal(format!(
                    "declared peer '{peer}' of group '{name}' missing from live scan"
                ))
            })
        })
        .collect()
}

/// Create the declared group (shared by create and restore paths) with its
/// declared membership applied in the same call, then record it as applied.
async fn create_group(
    client: &NetBirdClient,
    server: &ServerConfig,
    name: &str,
    member_ids: Vec<String>,
    ledger: &mut Ledger,
) -> Result<(), NetstateError> {
    let group = server
        .groups
        .iter()
        .find(|g| g.name == name)
        .ok_or_else(|| {
            NetstateError::Internal(format!("declared group '{name}' vanished during apply"))
        })?;

    let created = client
        .create_group(&GroupRequest {
            name: group.name.clone(),
            peers: member_ids,
        })
        .await?;

    tracing::info!(group = %group.name, id = %created.id, "created group");

    let key = Ledger::key(KIND_GROUP, name);
    let entry = ledger.entry_mut_or_default(&key);
    entry.declared_hash = Some(group_spec_hash(&group.name, &group.peers));
    entry.applied_hash = Some(group_spec_hash(&group.name, &group.peers));
    entry.origin = Origin::Declared;
    entry.decision = Decision::Applied;
    entry.history.push(HistoryEvent {
        at: now_epoch_secs(),
        event: "apply".to_string(),
        detail: "created group".to_string(),
    });

    Ok(())
}

/// Restore a declared group's membership after a discarded manual change:
/// rewrite the live group's peer list to match the declaration.
async fn restore_group_membership(
    client: &NetBirdClient,
    server: &ServerConfig,
    scan: &Scan,
    name: &str,
    ledger: &mut Ledger,
) -> Result<(), NetstateError> {
    let group = server
        .groups
        .iter()
        .find(|g| g.name == name)
        .ok_or_else(|| {
            NetstateError::Internal(format!("declared group '{name}' vanished during apply"))
        })?;

    let id = scan.live_by_name.get(name).ok_or_else(|| {
        NetstateError::Internal(format!("live group '{name}' vanished during apply"))
    })?;
    let member_ids = membership_ids(server, scan, name)?;

    client
        .update_group(
            id,
            &GroupRequest {
                name: group.name.clone(),
                peers: member_ids,
            },
        )
        .await?;

    tracing::info!(group = %group.name, "restored declared group membership");
    record_applied_spec(ledger, name, &group_spec_hash(&group.name, &group.peers));
    Ok(())
}

/// Record that a manual-new group was rejected and deleted.
fn record_deleted(ledger: &mut Ledger, name: &str) {
    let key = Ledger::key(KIND_GROUP, name);
    let entry = ledger.entry_mut_or_default(&key);
    entry.decision = Decision::Discard;
    entry.origin = Origin::Manual;
    entry.history.push(HistoryEvent {
        at: now_epoch_secs(),
        event: "discard".to_string(),
        detail: "rejected manual group; deleted".to_string(),
    });
}

/// Record that a resource's live state matches the declared spec again.
fn record_applied_spec(ledger: &mut Ledger, name: &str, hash: &str) {
    let key = Ledger::key(KIND_GROUP, name);
    let entry = ledger.entry_mut_or_default(&key);
    entry.decision = Decision::Applied;
    entry.origin = Origin::Declared;
    entry.applied_hash = Some(hash.to_string());
    entry.history.push(HistoryEvent {
        at: now_epoch_secs(),
        event: "discard".to_string(),
        detail: "rejected manual change; restored declared state".to_string(),
    });
}

#[cfg(test)]
mod apply_tests {
    use super::*;
    use crate::config::tool::{ManualChangesConfig, NetbirdConfig};
    use crate::resources::group::Group;
    use serde_json::json;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn tool(mode: &str) -> ToolConfig {
        ToolConfig {
            manual_changes: ManualChangesConfig {
                mode: mode.to_string(),
            },
            resources: vec![KIND_GROUP.to_string()],
            state_file: None,
            netbird: NetbirdConfig::default(),
        }
    }

    async fn client_for(base_url: &str) -> NetBirdClient {
        NetBirdClient::new(&NetbirdConfig {
            management_url: Some(base_url.to_string()),
            api_token: Some("test-token".to_string()),
        })
        .expect("client should build when a token is present")
    }

    async fn mock_no_peers(server: &MockServer) {
        Mock::given(method("GET"))
            .and(path("/api/peers"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
            .mount(server)
            .await;
    }

    async fn live_rogue() -> MockServer {
        let server = MockServer::start().await;
        mock_no_peers(&server).await;
        Mock::given(method("GET"))
            .and(path("/api/groups"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_json(json!([{ "id": "rogue-g", "name": "rogue" }])),
            )
            .mount(&server)
            .await;
        server
    }

    async fn expect_delete(server: &MockServer) {
        Mock::given(method("DELETE"))
            .and(path("/api/groups/rogue-g"))
            .respond_with(ResponseTemplate::new(204))
            .mount(server)
            .await;
    }

    #[tokio::test]
    async fn reject_mode_deletes_manual_new_group() {
        let server = live_rogue().await;
        expect_delete(&server).await;

        let client = client_for(&server.uri()).await;
        let config = ServerConfig {
            groups: vec![],
            peers: vec![],
        };
        let mut ledger = Ledger::default();

        let report = apply(&client, &config, &tool("reject"), &mut ledger)
            .await
            .unwrap();

        assert_eq!(report.deleted(), 1);
        assert!(matches!(
            report.changes(),
            [Change::Deleted { name }] if name == "rogue"
        ));
        assert_eq!(
            ledger
                .entry(&Ledger::key("group", "rogue"))
                .unwrap()
                .decision,
            Decision::Discard
        );
    }

    #[tokio::test]
    async fn review_mode_pending_skips_manual_new() {
        let server = live_rogue().await;

        let client = client_for(&server.uri()).await;
        let config = ServerConfig {
            groups: vec![],
            peers: vec![],
        };
        let mut ledger = Ledger::default();

        let report = apply(&client, &config, &tool("review"), &mut ledger)
            .await
            .unwrap();

        assert_eq!(report.pending(), 1);
        assert!(matches!(
            report.changes(),
            [Change::SkippedPending { name }] if name == "rogue"
        ));
        let requests = server.received_requests().await.unwrap();
        let deletes: Vec<_> = requests
            .iter()
            .filter(|r| r.method.as_str() == "DELETE")
            .collect();
        assert!(
            deletes.is_empty(),
            "pending manual group must not be touched"
        );
    }

    #[tokio::test]
    async fn keep_decision_leaves_manual_new_alone() {
        let server = live_rogue().await;

        let client = client_for(&server.uri()).await;
        let config = ServerConfig {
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

        let report = apply(&client, &config, &tool("review"), &mut ledger)
            .await
            .unwrap();

        assert_eq!(report.kept(), 1);
        assert!(matches!(
            report.changes(),
            [Change::KeptManual { name }] if name == "rogue"
        ));
    }

    #[tokio::test]
    async fn discard_decision_deletes_on_apply() {
        let server = live_rogue().await;
        expect_delete(&server).await;

        let client = client_for(&server.uri()).await;
        let config = ServerConfig {
            groups: vec![],
            peers: vec![],
        };
        let mut ledger = Ledger::default();
        ledger.resources.insert(
            Ledger::key("group", "rogue"),
            crate::engine::state::Entry {
                decision: Decision::Discard,
                ..crate::engine::state::Entry::new()
            },
        );

        let report = apply(&client, &config, &tool("review"), &mut ledger)
            .await
            .unwrap();

        assert_eq!(report.deleted(), 1);
    }

    #[tokio::test]
    async fn manual_deleted_is_restored_after_discard() {
        let server = MockServer::start().await;
        mock_no_peers(&server).await;
        Mock::given(method("GET"))
            .and(path("/api/groups"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/api/groups"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": "prod-g",
                "name": "prod"
            })))
            .mount(&server)
            .await;

        let config = ServerConfig {
            groups: vec![Group {
                name: "prod".into(),
                description: String::new(),
                peers: vec![],
                source_file: None,
            }],
            peers: vec![],
        };
        let mut ledger = Ledger::default();
        ledger.resources.insert(
            Ledger::key("group", "prod"),
            crate::engine::state::Entry {
                declared_hash: Some("h".into()),
                applied_hash: Some("h".into()),
                decision: Decision::Discard,
                origin: Origin::Declared,
                history: vec![],
            },
        );

        let client = client_for(&server.uri()).await;
        let report = apply(&client, &config, &tool("review"), &mut ledger)
            .await
            .unwrap();

        assert_eq!(report.added(), 1);
        assert!(matches!(
            report.changes(),
            [Change::Restored { name }] if name == "prod"
        ));
        assert_eq!(
            ledger
                .entry(&Ledger::key("group", "prod"))
                .unwrap()
                .decision,
            Decision::Applied
        );
    }

    #[tokio::test]
    async fn discarded_membership_drift_restores_declared_members() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/groups"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([
                { "id": "prod-g", "name": "prod" }
            ])))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/peers"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([
                {
                    "id": "p1",
                    "name": "web-01",
                    "groups": [{ "id": "prod-g", "name": "prod" }]
                },
                {
                    "id": "p2",
                    "name": "db-01",
                    "groups": [{ "id": "prod-g", "name": "prod" }]
                }
            ])))
            .mount(&server)
            .await;
        Mock::given(method("PUT"))
            .and(path("/api/groups/prod-g"))
            .respond_with(
                ResponseTemplate::new(200).set_body_json(json!({ "id": "prod-g", "name": "prod" })),
            )
            .mount(&server)
            .await;

        let config = ServerConfig {
            groups: vec![Group {
                name: "prod".into(),
                description: String::new(),
                peers: vec!["web-01".into()],
                source_file: None,
            }],
            peers: vec![crate::resources::peer::Peer {
                name: "web-01".into(),
                description: String::new(),
                source_file: None,
            }],
        };
        let mut ledger = Ledger::default();
        ledger.resources.insert(
            Ledger::key("group", "prod"),
            crate::engine::state::Entry {
                decision: Decision::Discard,
                origin: Origin::Manual,
                ..crate::engine::state::Entry::new()
            },
        );

        let client = client_for(&server.uri()).await;
        let report = apply(&client, &config, &tool("review"), &mut ledger)
            .await
            .unwrap();

        assert_eq!(report.added(), 1);
        assert!(matches!(
            report.changes(),
            [Change::Restored { name }] if name == "prod"
        ));

        let requests = server.received_requests().await.unwrap();
        let put = requests
            .iter()
            .find(|r| r.method.as_str() == "PUT")
            .expect("PUT issued to restore membership");
        let body: serde_json::Value = serde_json::from_slice(&put.body).unwrap();
        assert_eq!(body["name"], "prod");
        assert_eq!(
            body["peers"],
            json!(["p1"]),
            "only declared member web-01 kept"
        );

        let entry = ledger.entry(&Ledger::key("group", "prod")).unwrap();
        assert_eq!(entry.decision, Decision::Applied);
        assert!(entry.applied_hash.is_some(), "applied hash recorded");
    }

    #[tokio::test]
    async fn missing_declared_peer_fails_before_apply() {
        let server = MockServer::start().await;
        mock_no_peers(&server).await;
        Mock::given(method("GET"))
            .and(path("/api/groups"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
            .mount(&server)
            .await;

        let config = ServerConfig {
            groups: vec![],
            peers: vec![crate::resources::peer::Peer {
                name: "no-such-peer".into(),
                description: String::new(),
                source_file: None,
            }],
        };
        let mut ledger = Ledger::default();
        let client = client_for(&server.uri()).await;

        let err = apply(&client, &config, &tool("review"), &mut ledger)
            .await
            .unwrap_err();
        assert!(matches!(err, NetstateError::Unreconcilable(_)));
    }
}
