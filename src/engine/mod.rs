pub mod diff;
pub mod state;

use std::collections::{HashMap, HashSet};

use crate::api::client::NetBirdClient;
use crate::api::groups::GroupRequest;
use crate::config::server::ServerConfig;
use crate::config::tool::{ManualChangeMode, ToolConfig};
use crate::engine::diff::GroupStatus;
use crate::engine::state::{
    group_spec_hash, now_epoch_secs, Decision, HistoryEvent, Ledger, Origin, StateStore,
};
use crate::errors::NetstateError;
use crate::resources::errors::ResourceError;

/// Resource kind used for ledger keys and scope checks.
const KIND_GROUP: &str = "group";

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

/// Result of a read-only analysis pass over the live org.
#[derive(Debug)]
pub struct Scan {
    /// Classification of every relevant group (declared first, then live-only).
    pub statuses: Vec<GroupStatus>,
    /// Live group name → API id, for any action that needs the id.
    pub live_by_name: HashMap<String, String>,
}

/// Analyze the live org against declared config and align the ledger.
///
/// This is the shared brain behind both `plan` (read-only report) and
/// `apply` (executes decisions). It:
/// 1. validates declared config and fails fast,
/// 2. fetches live groups,
/// 3. classifies drift,
/// 4. stages `pending` decisions for unresolved manual changes and records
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
        });
    }

    // Fail fast, before any network call, if the declaration is invalid.
    let mut seen_names = HashSet::new();
    for group in &server.groups {
        group.validate()?;
        if !seen_names.insert(group.name.as_str()) {
            return Err(NetstateError::Resource(ResourceError::DuplicateName {
                resource: KIND_GROUP.to_string(),
                name: group.name.clone(),
            }));
        }
    }

    let live = client.list_groups().await?;
    let live_by_name: HashMap<String, String> = live
        .iter()
        .map(|g| (g.name.clone(), g.id.clone()))
        .collect();

    let statuses = diff::classify_groups(&server.groups, &live, ledger);
    stage_ledger(server, &statuses, ledger);

    Ok(Scan {
        statuses,
        live_by_name,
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
        let hash = group_spec_hash(&group.name, &group.peers);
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
            entry.history.push(HistoryEvent {
                at: now_epoch_secs(),
                event: "manual_detected".to_string(),
                detail: status_description(status),
            });
        }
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
    let scan = scan(client, server, tool, ledger).await?;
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
                create_group(client, server, name, ledger).await?;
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
            GroupStatus::ManualModified { name } => {
                match resolve_manual_modified(mode, decision) {
                    ResolvedAction::StdRestore => {
                        // Peer membership comparison (v0.3) is what actually
                        // restores drift here; for groups nothing further is
                        // done in v0.2.
                        tracing::debug!(group = %name, "manual-modified group restored (no field-level drift in v0.2)");
                        record_applied_spec(ledger, name);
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
                    create_group(client, server, name, ledger).await?;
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

/// Create the declared group (shared by create and restore paths) and record
/// it as applied.
async fn create_group(
    client: &NetBirdClient,
    server: &ServerConfig,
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

    let created = client
        .create_group(&GroupRequest {
            name: group.name.clone(),
            peers: Vec::new(),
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
fn record_applied_spec(ledger: &mut Ledger, name: &str) {
    let key = Ledger::key(KIND_GROUP, name);
    let entry = ledger.entry_mut_or_default(&key);
    entry.decision = Decision::Applied;
    entry.origin = Origin::Declared;
    entry.history.push(HistoryEvent {
        at: now_epoch_secs(),
        event: "discard".to_string(),
        detail: "rejected manual change; restored declared state".to_string(),
    });
}

fn status_description(status: &GroupStatus) -> String {
    match status {
        GroupStatus::ManualNew { name } => format!("group '{name}' created outside git"),
        GroupStatus::ManualModified { name } => format!("group '{name}' modified outside git"),
        GroupStatus::ManualDeleted { name } => format!("group '{name}' deleted outside git"),
        GroupStatus::InSync { .. } | GroupStatus::DeclaredNew { .. } => String::new(),
    }
}

/// Whether the given resource kind is within the tool's management scope.
fn scope_enabled(tool: &ToolConfig, kind: &str) -> bool {
    !tool.resources.is_empty() && tool.resources.iter().any(|r| r == kind)
}

/// List all pending (awaiting-review) resources in the ledger.
pub fn list_pending(store: &StateStore) -> Result<Vec<String>, NetstateError> {
    let ledger = store.load()?;
    Ok(ledger
        .resources
        .iter()
        .filter(|(_, e)| e.decision == Decision::Pending)
        .map(|(key, _)| key.clone())
        .collect())
}

/// Resolve manual changes in the ledger to `keep` or `discard`.
///
/// Explicit targets may be pending, already-kept, or already-discarded manual
/// changes — decisions stay mutable until the next `apply`. Unknown resources
/// and tracked-but-applied (declared, in-sync) resources are rejected.
pub fn review(
    store: &StateStore,
    keep: &[String],
    discard: &[String],
    keep_all: bool,
    discard_all: bool,
) -> Result<ReviewReport, NetstateError> {
    let mut ledger = store.load()?;

    let mut targets: Vec<(String, Decision)> = Vec::new();

    for name in keep {
        let key = Ledger::key(KIND_GROUP, name);
        match ledger.entry(&key) {
            None => {
                return Err(NetstateError::Internal(format!(
                    "cannot keep '{name}': no ledger entry for it"
                )));
            }
            Some(e) if e.decision == Decision::Applied => {
                return Err(NetstateError::Internal(format!(
                    "cannot keep '{name}': it is tracked as applied, not as a manual change"
                )));
            }
            Some(_) => targets.push((key, Decision::Keep)),
        }
    }
    for name in discard {
        let key = Ledger::key(KIND_GROUP, name);
        match ledger.entry(&key) {
            None => {
                return Err(NetstateError::Internal(format!(
                    "cannot discard '{name}': no ledger entry for it"
                )));
            }
            Some(e) if e.decision == Decision::Applied => {
                return Err(NetstateError::Internal(format!(
                    "cannot discard '{name}': it is tracked as applied, not as a manual change"
                )));
            }
            Some(_) => targets.push((key, Decision::Discard)),
        }
    }
    let pending_keys: Vec<String> = ledger
        .resources
        .iter()
        .filter(|(_, e)| e.decision == Decision::Pending)
        .map(|(key, _)| key.clone())
        .collect();
    if keep_all {
        for key in &pending_keys {
            targets.push((key.clone(), Decision::Keep));
        }
    }
    if discard_all {
        for key in &pending_keys {
            targets.push((key.clone(), Decision::Discard));
        }
    }

    for (key, decision) in &targets {
        let (kind, name) = split_key(key);
        let entry = ledger.entry_mut_or_default(key);
        entry.decision = *decision;
        entry.origin = Origin::Manual;
        entry.history.push(HistoryEvent {
            at: now_epoch_secs(),
            event: match decision {
                Decision::Keep => "keep".to_string(),
                _ => "discard".to_string(),
            },
            detail: match decision {
                Decision::Keep => format!("keep manual change for {kind} '{name}'"),
                _ => format!("discard manual change for {kind} '{name}'"),
            },
        });
    }

    store.save(&ledger)?;

    let remaining = ledger
        .resources
        .values()
        .filter(|e| e.decision == Decision::Pending)
        .count();

    Ok(ReviewReport {
        resolved: targets.len(),
        remaining,
    })
}

fn split_key(key: &str) -> (&str, &str) {
    key.split_once('/').unwrap_or(("resource", key))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReviewReport {
    pub resolved: usize,
    pub remaining: usize,
}

#[cfg(test)]
mod scan_tests {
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
        let server = ServerConfig { groups: vec![] };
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

    #[test]
    fn review_resolves_pending_and_keeps_durable() {
        let dir = tempfile::TempDir::new().unwrap();
        let store = StateStore::new(dir.path().join("state.json"));
        let mut ledger = Ledger::default();
        ledger.resources.insert(
            Ledger::key("group", "rogue"),
            crate::engine::state::Entry {
                decision: Decision::Pending,
                ..crate::engine::state::Entry::new()
            },
        );
        store.save(&ledger).unwrap();

        let report = review(&store, &[], &["rogue".to_string()], false, false).unwrap();
        assert_eq!(report.resolved, 1);
        assert_eq!(report.remaining, 0);

        let reloaded = store.load().unwrap();
        let entry = reloaded.entry(&Ledger::key("group", "rogue")).unwrap();
        assert_eq!(entry.decision, Decision::Discard);
        assert!(entry.history.iter().any(|h| h.event == "discard"));
    }

    #[test]
    fn review_unknown_resource_is_an_error() {
        let dir = tempfile::TempDir::new().unwrap();
        let store = StateStore::new(dir.path().join("state.json"));
        store.save(&Ledger::default()).unwrap();

        let err = review(&store, &["nope".to_string()], &[], false, false).unwrap_err();
        assert!(matches!(err, NetstateError::Internal(_)));
    }

    #[test]
    fn review_can_redecide_an_already_resolved_entry() {
        let dir = tempfile::TempDir::new().unwrap();
        let store = StateStore::new(dir.path().join("state.json"));
        let mut ledger = Ledger::default();
        ledger.resources.insert(
            Ledger::key("group", "rogue"),
            crate::engine::state::Entry {
                decision: Decision::Keep,
                origin: Origin::Manual,
                ..crate::engine::state::Entry::new()
            },
        );
        store.save(&ledger).unwrap();

        let report = review(&store, &[], &["rogue".to_string()], false, false).unwrap();
        assert_eq!(report.resolved, 1);

        let reloaded = store.load().unwrap();
        assert_eq!(
            reloaded
                .entry(&Ledger::key("group", "rogue"))
                .unwrap()
                .decision,
            Decision::Discard
        );
    }

    #[test]
    fn review_rejects_applied_declared_resource() {
        let dir = tempfile::TempDir::new().unwrap();
        let store = StateStore::new(dir.path().join("state.json"));
        let mut ledger = Ledger::default();
        ledger.resources.insert(
            Ledger::key("group", "prod"),
            crate::engine::state::Entry {
                decision: Decision::Applied,
                origin: Origin::Declared,
                ..crate::engine::state::Entry::new()
            },
        );
        store.save(&ledger).unwrap();

        let err = review(&store, &["prod".to_string()], &[], false, false).unwrap_err();
        assert!(matches!(err, NetstateError::Internal(_)));
    }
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

    async fn live_rogue() -> MockServer {
        let server = MockServer::start().await;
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
        let config = ServerConfig { groups: vec![] };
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
        let config = ServerConfig { groups: vec![] };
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
        let config = ServerConfig { groups: vec![] };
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
        let config = ServerConfig { groups: vec![] };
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
}
