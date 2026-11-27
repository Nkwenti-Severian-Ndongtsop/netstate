mod context;
mod dns_settings;
mod groups;
mod nameserver_groups;
mod networks;
mod policies;
mod posture_checks;
mod setup_keys;

use crate::api::client::NetBirdClient;
use crate::config::server::ServerConfig;
use crate::config::tool::ToolConfig;
use crate::engine::diff::ResourceStatus;
use crate::engine::kinds::{
    KIND_DNS_SETTINGS, KIND_GROUP, KIND_NAMESERVER_GROUP, KIND_NETWORK, KIND_POLICY,
    KIND_POSTURE_CHECK, KIND_SETUP_KEY,
};
use crate::engine::scan::{self, NewPending};
use crate::engine::state::Ledger;
use crate::errors::NetstateError;

use context::{apply_batch, BatchCtx};
use dns_settings::DnsSettingsApplier;
use groups::GroupApplier;
use nameserver_groups::NameserverGroupApplier;
use networks::NetworkApplier;
use policies::PolicyApplier;
use posture_checks::PostureCheckApplier;
use setup_keys::SetupKeyApplier;

/// What `apply` intended to do (or did) to a declared/live resource.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    Created { kind: &'static str, name: String },
    Unchanged { kind: &'static str, name: String },
    Deleted { kind: &'static str, name: String },
    Restored { kind: &'static str, name: String },
    KeptManual { kind: &'static str, name: String },
    SkippedPending { kind: &'static str, name: String },
}

/// Human-readable summary of what an `apply` run did.
#[derive(Debug, Clone, Default)]
pub struct ApplyReport {
    changes: Vec<Change>,
    /// Manual changes newly staged as `pending` by this run's analysis (the
    /// dedup signal for out-of-band notifications).
    new_pending: Vec<NewPending>,
}

impl ApplyReport {
    pub fn changes(&self) -> &[Change] {
        &self.changes
    }

    /// Manual changes newly staged as pending during this run. Empty on
    /// re-runs that find no fresh drift, so callers can notify exactly once.
    pub fn new_pending(&self) -> &[NewPending] {
        &self.new_pending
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

/// Apply the declared state for all enabled kinds, honoring per-resource
/// decisions and the configured `manualChanges.mode`.
///
/// Resource appliers are independent modules. The order here is the dependency
/// order: posture checks, then groups, then policies. Each pass plans every
/// resource, runs the network writes concurrently, and only then commits the
/// ledger, so a failed write never leaves a half-recorded state.
pub async fn apply(
    client: &NetBirdClient,
    server: &ServerConfig,
    tool: &ToolConfig,
    ledger: &mut Ledger,
) -> Result<ApplyReport, NetstateError> {
    let scan = scan::scan(client, server, tool, ledger).await?;
    let mode = tool.manual_change_mode();
    let mut report = ApplyReport {
        changes: Vec::new(),
        new_pending: scan.new_pending.clone(),
    };

    let mut group_id_by_name = scan.group_id_by_name.clone();
    let mut posture_check_id_by_name = scan.posture_check_id_by_name.clone();

    let mut ctx = BatchCtx {
        client,
        server,
        scan: &scan,
        mode,
        ledger,
        group_id_by_name: &mut group_id_by_name,
        peer_id_by_name: &scan.peer_id_by_name,
        posture_check_id_by_name: &mut posture_check_id_by_name,
    };

    let posture_check_statuses: Vec<ResourceStatus> = scan
        .statuses
        .iter()
        .filter(|s| s.kind() == KIND_POSTURE_CHECK)
        .cloned()
        .collect();
    apply_batch(
        &mut ctx,
        &PostureCheckApplier,
        &posture_check_statuses,
        &mut report,
    )
    .await?;

    let group_statuses: Vec<ResourceStatus> = scan
        .statuses
        .iter()
        .filter(|s| s.kind() == KIND_GROUP)
        .cloned()
        .collect();
    apply_batch(&mut ctx, &GroupApplier, &group_statuses, &mut report).await?;

    let setup_key_statuses: Vec<ResourceStatus> = scan
        .statuses
        .iter()
        .filter(|s| s.kind() == KIND_SETUP_KEY)
        .cloned()
        .collect();
    apply_batch(&mut ctx, &SetupKeyApplier, &setup_key_statuses, &mut report).await?;

    let dns_settings_statuses: Vec<ResourceStatus> = scan
        .statuses
        .iter()
        .filter(|s| s.kind() == KIND_DNS_SETTINGS)
        .cloned()
        .collect();
    apply_batch(
        &mut ctx,
        &DnsSettingsApplier,
        &dns_settings_statuses,
        &mut report,
    )
    .await?;

    let nameserver_group_statuses: Vec<ResourceStatus> = scan
        .statuses
        .iter()
        .filter(|s| s.kind() == KIND_NAMESERVER_GROUP)
        .cloned()
        .collect();
    apply_batch(
        &mut ctx,
        &NameserverGroupApplier,
        &nameserver_group_statuses,
        &mut report,
    )
    .await?;

    let network_statuses: Vec<ResourceStatus> = scan
        .statuses
        .iter()
        .filter(|s| s.kind() == KIND_NETWORK)
        .cloned()
        .collect();
    apply_batch(&mut ctx, &NetworkApplier, &network_statuses, &mut report).await?;

    let policy_statuses: Vec<ResourceStatus> = scan
        .statuses
        .iter()
        .filter(|s| s.kind() == KIND_POLICY)
        .cloned()
        .collect();
    apply_batch(&mut ctx, &PolicyApplier, &policy_statuses, &mut report).await?;

    Ok(report)
}
