use std::collections::HashMap;
use std::sync::Arc;

use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use crate::api::client::NetBirdClient;
use crate::api::groups::GroupRequest;
use crate::api::policies::{PolicyRequest, PolicyRuleRequest};
use crate::config::server::ServerConfig;
use crate::config::tool::{ManualChangeMode, ToolConfig};
use crate::engine::diff::ResourceStatus;
use crate::engine::kinds::{KIND_GROUP, KIND_POLICY};
use crate::engine::scan::{self, NewPending, Scan};
use crate::engine::state::{
    group_spec_hash, now_epoch_secs, policy_spec_hash, Decision, HistoryEvent, Ledger, Origin,
};
use crate::errors::NetstateError;
use crate::resources::policy::declared_policy_spec;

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
/// Ordering matters: groups are reconciled first (creates/restores update a
/// live group-id map), then policies, which may reference groups that were
/// just created. Within each kind the pass is three-phase — plan every
/// resource, run the network writes concurrently, then commit the ledger and
/// report in status order — so the ledger is only touched once every write
/// in the pass succeeded.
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

    // Live group ids plus any groups this run creates/restores, so a policy
    // can reference a group created in the same apply.
    let mut group_id_by_name: HashMap<String, String> = scan.group_id_by_name.clone();

    let mut ctx = ApplyCtx {
        client,
        server,
        scan: &scan,
        ledger,
        mode,
    };

    let group_statuses: Vec<&ResourceStatus> = ctx
        .scan
        .statuses
        .iter()
        .filter(|s| s.kind() == KIND_GROUP)
        .collect();
    batch_groups(
        &mut ctx,
        &group_statuses,
        &mut group_id_by_name,
        &mut report,
    )
    .await?;

    let policy_statuses: Vec<&ResourceStatus> = ctx
        .scan
        .statuses
        .iter()
        .filter(|s| s.kind() == KIND_POLICY)
        .collect();
    batch_policies(&mut ctx, &policy_statuses, &group_id_by_name, &mut report).await?;

    Ok(report)
}

/// Immutable context shared across per-resource apply steps.
struct ApplyCtx<'a> {
    client: &'a NetBirdClient,
    server: &'a ServerConfig,
    scan: &'a Scan,
    ledger: &'a mut Ledger,
    mode: ManualChangeMode,
}

/// Maximum number of NetBird write operations issued concurrently within one
/// pass. The API documents no burst limit; 8 keeps big-org applies fast while
/// staying well clear of any per-minute throttling.
const MAX_CONCURRENT_WRITES: usize = 8;

/// A write operation on a live NetBird resource, staged during planning and
/// executed (bound-concurrently) in `run_writes`.
#[derive(Debug, Clone)]
enum WriteOp {
    CreateGroup {
        name: String,
        request: GroupRequest,
    },
    UpdateGroup {
        id: String,
        request: GroupRequest,
    },
    DeleteGroup {
        id: String,
    },
    CreatePolicy {
        name: String,
        request: PolicyRequest,
    },
    UpdatePolicy {
        id: String,
        request: PolicyRequest,
    },
    DeletePolicy {
        id: String,
    },
}

/// The observable result of one network write. The variant tells a commit
/// step whether a new live id appeared (create) without re-querying, and is
/// erased to `unreachable!` if it does not match the resource kind.
#[derive(Debug)]
enum WriteOutcome {
    CreatedGroup { id: String },
    CreatedPolicy,
    Updated,
    Deleted,
}

/// One per-resource plan: the change to report and — when something needs to
/// touch NetBird — the batch slot holding its write op.
struct Planned {
    change: Change,
    op_slot: Option<usize>,
}

/// Non-API choices the apply engine can make for a status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ResolvedAction {
    /// Do something concrete: delete a manual-new resource, restore declared.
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

fn decision_for(ledger: &Ledger, kind: &str, name: &str) -> Decision {
    ledger
        .entry(&Ledger::key(kind, name))
        .map(|e| e.decision)
        .unwrap_or(Decision::Pending)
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

/// Build the API request that reproduces a declared policy.
///
/// Sources/destinations are group names; they must resolve to live group ids
/// (from the scan, including groups created earlier in this run).
fn build_policy_request(
    server: &ServerConfig,
    name: &str,
    group_id_by_name: &HashMap<String, String>,
) -> Result<PolicyRequest, NetstateError> {
    let policy = server
        .policies
        .iter()
        .find(|p| p.name == name)
        .ok_or_else(|| {
            NetstateError::Internal(format!("declared policy '{name}' vanished during apply"))
        })?;

    let rules = policy
        .rules
        .iter()
        .map(|rule| {
            let sources = resolve_groups(&rule.sources, group_id_by_name, name, &rule.name)?;
            let destinations =
                resolve_groups(&rule.destinations, group_id_by_name, name, &rule.name)?;
            Ok(PolicyRuleRequest {
                name: rule.name.clone(),
                description: rule.description.clone(),
                enabled: rule.enabled,
                action: rule.action,
                bidirectional: rule.bidirectional,
                protocol: rule.protocol,
                port_ranges: crate::resources::policy::canonical_ports(
                    &rule.ports,
                    &rule.port_ranges,
                ),
                sources,
                destinations,
            })
        })
        .collect::<Result<Vec<_>, NetstateError>>()?;

    Ok(PolicyRequest {
        name: policy.name.clone(),
        description: policy.description.clone(),
        enabled: policy.enabled,
        source_posture_checks: vec![],
        rules,
    })
}

fn resolve_groups(
    names: &[String],
    group_id_by_name: &HashMap<String, String>,
    policy: &str,
    rule: &str,
) -> Result<Vec<String>, NetstateError> {
    names
        .iter()
        .map(|group| {
            group_id_by_name.get(group).cloned().ok_or_else(|| {
                NetstateError::Internal(format!(
                    "policy '{policy}' rule '{rule}' references group '{group}' \
                     which has no live id during apply"
                ))
            })
        })
        .collect()
}

/// Execute staged write ops concurrently, bounded by `MAX_CONCURRENT_WRITES`,
/// collecting results keyed by their original slot. The first failing op is
/// returned, dropping the batch (which aborts any still-pending tasks) and
/// leaving the ledger untouched — the sequential engine's all-or-nothing
/// property is preserved.
async fn run_writes(
    client: &NetBirdClient,
    ops: Vec<(usize, WriteOp)>,
) -> Result<HashMap<usize, WriteOutcome>, NetstateError> {
    let semaphore = Arc::new(Semaphore::new(MAX_CONCURRENT_WRITES));
    let mut tasks = JoinSet::new();
    for (slot, op) in ops {
        let client = client.clone();
        let semaphore = semaphore.clone();
        tasks.spawn(async move {
            let _permit = semaphore.acquire_owned().await.expect("semaphore acquired");
            run_write(&client, op).await.map(|outcome| (slot, outcome))
        });
    }

    let mut outcomes = HashMap::new();
    while let Some(joined) = tasks.join_next().await {
        let (slot, outcome) = joined
            .map_err(|e| NetstateError::Internal(format!("apply write task panicked: {e}")))??;
        outcomes.insert(slot, outcome);
    }
    Ok(outcomes)
}

/// Perform a single NetBird write, logging what happened.
async fn run_write(client: &NetBirdClient, op: WriteOp) -> Result<WriteOutcome, NetstateError> {
    match op {
        WriteOp::CreateGroup { name, request } => {
            let created = client.create_group(&request).await?;
            tracing::info!(group = %name, id = %created.id, "created group");
            Ok(WriteOutcome::CreatedGroup { id: created.id })
        }
        WriteOp::UpdateGroup { id, request } => {
            let updated = client.update_group(&id, &request).await?;
            tracing::info!(group = %updated.name, "restored declared group membership");
            Ok(WriteOutcome::Updated)
        }
        WriteOp::DeleteGroup { id } => {
            client.delete_group(&id).await?;
            tracing::info!(group_id = %id, "deleted group");
            Ok(WriteOutcome::Deleted)
        }
        WriteOp::CreatePolicy { name, request } => {
            let created = client.create_policy(&request).await?;
            tracing::info!(policy = %name, id = %created.id, "created policy");
            Ok(WriteOutcome::CreatedPolicy)
        }
        WriteOp::UpdatePolicy { id, request } => {
            let updated = client.update_policy(&id, &request).await?;
            tracing::info!(policy = %updated.name, "restored declared policy");
            Ok(WriteOutcome::Updated)
        }
        WriteOp::DeletePolicy { id } => {
            client.delete_policy(&id).await?;
            tracing::info!(policy_id = %id, "deleted policy");
            Ok(WriteOutcome::Deleted)
        }
    }
}

/// Group pass: plan every status, run the writes concurrently, then commit
/// the ledger and report in original status order.
async fn batch_groups(
    ctx: &mut ApplyCtx<'_>,
    statuses: &[&ResourceStatus],
    group_id_by_name: &mut HashMap<String, String>,
    report: &mut ApplyReport,
) -> Result<(), NetstateError> {
    let mut plans = Vec::with_capacity(statuses.len());
    let mut ops: Vec<(usize, WriteOp)> = Vec::new();

    for status in statuses {
        let name = status.name();
        let decision = decision_for(ctx.ledger, KIND_GROUP, name);
        let (change, op) = plan_group(ctx, status, decision)?;
        let op_slot = match op {
            Some(op) => {
                let slot = ops.len();
                ops.push((slot, op));
                Some(slot)
            }
            None => None,
        };
        plans.push(Planned { change, op_slot });
    }

    let outcomes = run_writes(ctx.client, ops).await?;

    for (status, plan) in statuses.iter().zip(plans.iter()) {
        let name = status.name();
        if let Some(slot) = plan.op_slot {
            match outcomes
                .get(&slot)
                .expect("every staged write must yield an outcome")
            {
                WriteOutcome::CreatedGroup { id } => {
                    group_id_by_name.insert(name.to_string(), id.clone());
                    record_group_created(ctx.ledger, ctx.server, name);
                }
                WriteOutcome::Updated => record_group_restored(ctx.ledger, ctx.server, name),
                WriteOutcome::Deleted => record_deleted(ctx.ledger, KIND_GROUP, name),
                _ => unreachable!("group write returned a non-group outcome"),
            }
        }
        report.changes.push(plan.change.clone());
    }
    Ok(())
}

/// Decide what to do with one group status and build its write op (if any),
/// mirroring the sequential engine's per-status choices exactly.
fn plan_group(
    ctx: &ApplyCtx<'_>,
    status: &ResourceStatus,
    decision: Decision,
) -> Result<(Change, Option<WriteOp>), NetstateError> {
    let kind = KIND_GROUP;
    tracing::debug!(kind, name = %status.name(), ?decision, "planning group apply");
    match status {
        ResourceStatus::InSync { name, .. } => Ok((
            Change::Unchanged {
                kind,
                name: name.clone(),
            },
            None,
        )),
        ResourceStatus::DeclaredNew { name, .. } => {
            let group = ctx
                .server
                .groups
                .iter()
                .find(|g| g.name == *name)
                .ok_or_else(|| {
                    NetstateError::Internal(format!(
                        "declared group '{name}' vanished during apply"
                    ))
                })?;
            let member_ids = membership_ids(ctx.server, ctx.scan, name)?;
            Ok((
                Change::Created {
                    kind,
                    name: name.clone(),
                },
                Some(WriteOp::CreateGroup {
                    name: name.clone(),
                    request: GroupRequest {
                        name: group.name.clone(),
                        peers: member_ids,
                    },
                }),
            ))
        }
        ResourceStatus::ManualNew { name, .. } => match resolve_manual_new(ctx.mode, decision) {
            ResolvedAction::StdDelete => {
                let id = ctx
                    .scan
                    .group_id_by_name
                    .get(name)
                    .cloned()
                    .ok_or_else(|| {
                        NetstateError::Internal(format!(
                            "live group '{name}' vanished during apply"
                        ))
                    })?;
                Ok((
                    Change::Deleted {
                        kind,
                        name: name.clone(),
                    },
                    Some(WriteOp::DeleteGroup { id }),
                ))
            }
            ResolvedAction::StdRestore => Ok((
                Change::Restored {
                    kind,
                    name: name.clone(),
                },
                None,
            )),
            ResolvedAction::None => Ok((
                Change::KeptManual {
                    kind,
                    name: name.clone(),
                },
                None,
            )),
            ResolvedAction::Skip => Ok((
                Change::SkippedPending {
                    kind,
                    name: name.clone(),
                },
                None,
            )),
        },
        ResourceStatus::ManualModified { name, .. } => {
            match resolve_manual_modified(ctx.mode, decision) {
                ResolvedAction::StdRestore => {
                    let group = ctx
                        .server
                        .groups
                        .iter()
                        .find(|g| g.name == *name)
                        .ok_or_else(|| {
                            NetstateError::Internal(format!(
                                "declared group '{name}' vanished during apply"
                            ))
                        })?;
                    let id = ctx
                        .scan
                        .group_id_by_name
                        .get(name)
                        .cloned()
                        .ok_or_else(|| {
                            NetstateError::Internal(format!(
                                "live group '{name}' vanished during apply"
                            ))
                        })?;
                    let member_ids = membership_ids(ctx.server, ctx.scan, name)?;
                    Ok((
                        Change::Restored {
                            kind,
                            name: name.clone(),
                        },
                        Some(WriteOp::UpdateGroup {
                            id,
                            request: GroupRequest {
                                name: group.name.clone(),
                                peers: member_ids,
                            },
                        }),
                    ))
                }
                ResolvedAction::None => Ok((
                    Change::KeptManual {
                        kind,
                        name: name.clone(),
                    },
                    None,
                )),
                ResolvedAction::Skip => Ok((
                    Change::SkippedPending {
                        kind,
                        name: name.clone(),
                    },
                    None,
                )),
                ResolvedAction::StdDelete => Ok((
                    Change::Deleted {
                        kind,
                        name: name.clone(),
                    },
                    None,
                )),
            }
        }
        ResourceStatus::ManualDeleted { name, .. } => {
            match resolve_manual_deleted(ctx.mode, decision) {
                ResolvedAction::StdRestore => {
                    let group = ctx
                        .server
                        .groups
                        .iter()
                        .find(|g| g.name == *name)
                        .ok_or_else(|| {
                            NetstateError::Internal(format!(
                                "declared group '{name}' vanished during apply"
                            ))
                        })?;
                    let member_ids = membership_ids(ctx.server, ctx.scan, name)?;
                    Ok((
                        Change::Restored {
                            kind,
                            name: name.clone(),
                        },
                        Some(WriteOp::CreateGroup {
                            name: name.clone(),
                            request: GroupRequest {
                                name: group.name.clone(),
                                peers: member_ids,
                            },
                        }),
                    ))
                }
                ResolvedAction::None => Ok((
                    Change::KeptManual {
                        kind,
                        name: name.clone(),
                    },
                    None,
                )),
                ResolvedAction::Skip => Ok((
                    Change::SkippedPending {
                        kind,
                        name: name.clone(),
                    },
                    None,
                )),
                ResolvedAction::StdDelete => Ok((
                    Change::Deleted {
                        kind,
                        name: name.clone(),
                    },
                    None,
                )),
            }
        }
    }
}

/// Policy pass: plan every status, run the writes concurrently, then commit.
/// Runs only after the group pass commits, so `group_id_by_name` is final.
async fn batch_policies(
    ctx: &mut ApplyCtx<'_>,
    statuses: &[&ResourceStatus],
    group_id_by_name: &HashMap<String, String>,
    report: &mut ApplyReport,
) -> Result<(), NetstateError> {
    let mut plans = Vec::with_capacity(statuses.len());
    let mut ops: Vec<(usize, WriteOp)> = Vec::new();

    for status in statuses {
        let name = status.name();
        let decision = decision_for(ctx.ledger, KIND_POLICY, name);
        let (change, op) = plan_policy(ctx, status, decision, group_id_by_name)?;
        let op_slot = match op {
            Some(op) => {
                let slot = ops.len();
                ops.push((slot, op));
                Some(slot)
            }
            None => None,
        };
        plans.push(Planned { change, op_slot });
    }

    let outcomes = run_writes(ctx.client, ops).await?;

    for (status, plan) in statuses.iter().zip(plans.iter()) {
        let name = status.name();
        if let Some(slot) = plan.op_slot {
            match outcomes
                .get(&slot)
                .expect("every staged write must yield an outcome")
            {
                WriteOutcome::Updated | WriteOutcome::CreatedPolicy => {
                    record_policy_applied(ctx.ledger, ctx.server, name)
                }
                WriteOutcome::Deleted => record_deleted(ctx.ledger, KIND_POLICY, name),
                _ => unreachable!("policy write returned a non-policy outcome"),
            }
        }
        report.changes.push(plan.change.clone());
    }
    Ok(())
}

/// Decide what to do with one policy status and build its write op (if any),
/// mirroring the sequential engine's per-status choices exactly.
///
/// Manual-new policies are never auto-deleted in reject mode — only an
/// explicit `review --discard` deletes them (NetBird won't let a config that
/// removes a live firewall rule silently apply).
fn plan_policy(
    ctx: &ApplyCtx<'_>,
    status: &ResourceStatus,
    decision: Decision,
    group_id_by_name: &HashMap<String, String>,
) -> Result<(Change, Option<WriteOp>), NetstateError> {
    let kind = KIND_POLICY;
    tracing::debug!(kind, name = %status.name(), ?decision, "planning policy apply");
    match status {
        ResourceStatus::InSync { name, .. } => Ok((
            Change::Unchanged {
                kind,
                name: name.clone(),
            },
            None,
        )),
        ResourceStatus::DeclaredNew { name, .. } => {
            let request = build_policy_request(ctx.server, name, group_id_by_name)?;
            Ok((
                Change::Created {
                    kind,
                    name: name.clone(),
                },
                Some(WriteOp::CreatePolicy {
                    name: name.clone(),
                    request,
                }),
            ))
        }
        ResourceStatus::ManualNew { name, .. } => match resolve_manual_new(ctx.mode, decision) {
            ResolvedAction::StdDelete if decision == Decision::Discard => {
                let id = ctx
                    .scan
                    .policy_id_by_name
                    .get(name)
                    .cloned()
                    .ok_or_else(|| {
                        NetstateError::Internal(format!(
                            "live policy '{name}' vanished during apply"
                        ))
                    })?;
                Ok((
                    Change::Deleted {
                        kind,
                        name: name.clone(),
                    },
                    Some(WriteOp::DeletePolicy { id }),
                ))
            }
            ResolvedAction::StdDelete => {
                tracing::warn!(
                    policy = %name,
                    "manual policy left in place (reject mode does not delete manual policies)"
                );
                Ok((
                    Change::KeptManual {
                        kind,
                        name: name.clone(),
                    },
                    None,
                ))
            }
            ResolvedAction::StdRestore => Ok((
                Change::Restored {
                    kind,
                    name: name.clone(),
                },
                None,
            )),
            ResolvedAction::None => Ok((
                Change::KeptManual {
                    kind,
                    name: name.clone(),
                },
                None,
            )),
            ResolvedAction::Skip => Ok((
                Change::SkippedPending {
                    kind,
                    name: name.clone(),
                },
                None,
            )),
        },
        ResourceStatus::ManualModified { name, .. } => {
            match resolve_manual_modified(ctx.mode, decision) {
                ResolvedAction::StdRestore => {
                    let id = ctx
                        .scan
                        .policy_id_by_name
                        .get(name)
                        .cloned()
                        .ok_or_else(|| {
                            NetstateError::Internal(format!(
                                "live policy '{name}' vanished during apply"
                            ))
                        })?;
                    let request = build_policy_request(ctx.server, name, group_id_by_name)?;
                    Ok((
                        Change::Restored {
                            kind,
                            name: name.clone(),
                        },
                        Some(WriteOp::UpdatePolicy { id, request }),
                    ))
                }
                ResolvedAction::None => Ok((
                    Change::KeptManual {
                        kind,
                        name: name.clone(),
                    },
                    None,
                )),
                ResolvedAction::Skip => Ok((
                    Change::SkippedPending {
                        kind,
                        name: name.clone(),
                    },
                    None,
                )),
                ResolvedAction::StdDelete => Ok((
                    Change::Deleted {
                        kind,
                        name: name.clone(),
                    },
                    None,
                )),
            }
        }
        ResourceStatus::ManualDeleted { name, .. } => {
            match resolve_manual_deleted(ctx.mode, decision) {
                ResolvedAction::StdRestore => {
                    let request = build_policy_request(ctx.server, name, group_id_by_name)?;
                    Ok((
                        Change::Restored {
                            kind,
                            name: name.clone(),
                        },
                        Some(WriteOp::CreatePolicy {
                            name: name.clone(),
                            request,
                        }),
                    ))
                }
                ResolvedAction::None => Ok((
                    Change::KeptManual {
                        kind,
                        name: name.clone(),
                    },
                    None,
                )),
                ResolvedAction::Skip => Ok((
                    Change::SkippedPending {
                        kind,
                        name: name.clone(),
                    },
                    None,
                )),
                ResolvedAction::StdDelete => Ok((
                    Change::Deleted {
                        kind,
                        name: name.clone(),
                    },
                    None,
                )),
            }
        }
    }
}

/// Record a created/restored group as applied (create and restore paths share
/// the same bookkeeping).
fn record_group_created(ledger: &mut Ledger, server: &ServerConfig, name: &str) {
    let group = server
        .groups
        .iter()
        .find(|g| g.name == name)
        .expect("declared group vanished during apply bookkeeping");
    let hash = group_spec_hash(&group.name, &group.peers);
    let key = Ledger::key(KIND_GROUP, name);
    let entry = ledger.entry_mut_or_default(&key);
    entry.declared_hash = Some(hash.clone());
    entry.applied_hash = Some(hash);
    entry.origin = Origin::Declared;
    entry.decision = Decision::Applied;
    entry.history.push(HistoryEvent {
        at: now_epoch_secs(),
        event: "apply".to_string(),
        detail: "created group".to_string(),
    });
}

/// Record that a group's membership was restored to the declared state.
fn record_group_restored(ledger: &mut Ledger, server: &ServerConfig, name: &str) {
    let group = server
        .groups
        .iter()
        .find(|g| g.name == name)
        .expect("declared group vanished during apply bookkeeping");
    record_applied_spec(
        ledger,
        KIND_GROUP,
        name,
        &group_spec_hash(&group.name, &group.peers),
    );
}
fn record_deleted(ledger: &mut Ledger, kind: &str, name: &str) {
    let key = Ledger::key(kind, name);
    let entry = ledger.entry_mut_or_default(&key);
    entry.decision = Decision::Discard;
    entry.origin = Origin::Manual;
    entry.history.push(HistoryEvent {
        at: now_epoch_secs(),
        event: "discard".to_string(),
        detail: format!("rejected manual {kind}; deleted"),
    });
}

/// Record that a resource's live state matches the declared spec again.
fn record_applied_spec(ledger: &mut Ledger, kind: &str, name: &str, hash: &str) {
    let key = Ledger::key(kind, name);
    let entry = ledger.entry_mut_or_default(&key);
    entry.decision = Decision::Applied;
    entry.origin = Origin::Declared;
    entry.applied_hash = Some(hash.to_string());
    entry.history.push(HistoryEvent {
        at: now_epoch_secs(),
        event: "discard".to_string(),
        detail: format!("rejected manual change to {kind}; restored declared state"),
    });
}

/// Record a policy as applied after create/restore.
fn record_policy_applied(ledger: &mut Ledger, server: &ServerConfig, name: &str) {
    let policy = server
        .policies
        .iter()
        .find(|p| p.name == name)
        .expect("declared policy vanished during apply bookkeeping");
    let hash = policy_spec_hash(&declared_policy_spec(policy));
    let key = Ledger::key(KIND_POLICY, name);
    let entry = ledger.entry_mut_or_default(&key);
    entry.declared_hash = Some(hash.clone());
    entry.applied_hash = Some(hash);
    entry.origin = Origin::Declared;
    entry.decision = Decision::Applied;
    entry.history.push(HistoryEvent {
        at: now_epoch_secs(),
        event: "apply".to_string(),
        detail: "applied declared policy".to_string(),
    });
}
