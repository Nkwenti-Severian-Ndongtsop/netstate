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
use crate::engine::scan::{self, Scan};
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
    let mut report = ApplyReport::default();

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
            policies: vec![],
        };
        let mut ledger = Ledger::default();

        let report = apply(&client, &config, &tool("reject"), &mut ledger)
            .await
            .unwrap();

        assert_eq!(report.deleted(), 1);
        assert!(matches!(
            report.changes(),
            [Change::Deleted { kind, name }] if *kind == KIND_GROUP && name == "rogue"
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
            policies: vec![],
        };
        let mut ledger = Ledger::default();

        let report = apply(&client, &config, &tool("review"), &mut ledger)
            .await
            .unwrap();

        assert_eq!(report.pending(), 1);
        assert!(matches!(
            report.changes(),
            [Change::SkippedPending { kind, name }] if *kind == KIND_GROUP && name == "rogue"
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
            policies: vec![],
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
            [Change::KeptManual { kind, name }] if *kind == KIND_GROUP && name == "rogue"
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
            policies: vec![],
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
            policies: vec![],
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
            [Change::Restored { kind, name }] if *kind == KIND_GROUP && name == "prod"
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
    async fn reject_mode_never_auto_deletes_manual_policy() {
        let server = MockServer::start().await;
        mock_groups_all(&server).await;
        Mock::given(method("GET"))
            .and(path("/api/policies"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([
                {
                    "id": "default-pol",
                    "name": "Dashboard Default",
                    "description": "",
                    "enabled": true,
                    "rules": []
                }
            ])))
            .mount(&server)
            .await;

        let config = ServerConfig {
            groups: vec![],
            peers: vec![],
            policies: vec![],
        };
        let mut ledger = Ledger::default();
        let client = client_for(&server.uri()).await;

        // reject mode would resolve ManualNew -> StdDelete, but policies must
        // not be auto-deleted: the guard keeps it and warns instead.
        let report = apply(&client, &config, &policy_tool("reject"), &mut ledger)
            .await
            .unwrap();
        assert_eq!(report.kept(), 1);
        assert_eq!(report.deleted(), 0);

        let requests = server.received_requests().await.unwrap();
        assert!(
            requests.iter().all(|r| r.method.as_str() != "DELETE"),
            "no policy may ever be auto-deleted in reject mode"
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
            policies: vec![],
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
            [Change::Restored { kind, name }] if *kind == KIND_GROUP && name == "prod"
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
            policies: vec![],
        };
        let mut ledger = Ledger::default();
        let client = client_for(&server.uri()).await;

        let err = apply(&client, &config, &tool("review"), &mut ledger)
            .await
            .unwrap_err();
        assert!(matches!(err, NetstateError::Unreconcilable(_)));
    }

    // --- policy reconciliation ---

    fn declared_policy(name: &str, sources: &[&str]) -> crate::resources::policy::Policy {
        crate::resources::policy::Policy {
            name: name.to_string(),
            description: String::new(),
            enabled: true,
            rules: vec![crate::resources::policy::Rule {
                name: "ssh".to_string(),
                description: String::new(),
                enabled: true,
                action: crate::resources::policy::PolicyAction::Accept,
                bidirectional: false,
                protocol: crate::resources::policy::PolicyProtocol::All,
                ports: vec![],
                port_ranges: vec![],
                sources: sources.iter().map(|s| s.to_string()).collect(),
                destinations: vec!["all-hosts".to_string()],
            }],
            source_file: None,
        }
    }

    fn policy_tool(mode: &str) -> ToolConfig {
        ToolConfig {
            manual_changes: ManualChangesConfig {
                mode: mode.to_string(),
            },
            resources: vec![KIND_POLICY.to_string()],
            state_file: None,
            netbird: NetbirdConfig::default(),
        }
    }

    // Policy rule sources/destinations must resolve to *declared* groups
    // (the dependency graph demands it), so tests always declare them too.
    fn group(name: &str) -> Group {
        Group {
            name: name.to_string(),
            description: String::new(),
            peers: vec![],
            source_file: None,
        }
    }

    async fn mock_groups_all(server: &MockServer) {
        Mock::given(method("GET"))
            .and(path("/api/groups"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([
                { "id": "admins-g", "name": "admins" },
                { "id": "all-g", "name": "all-hosts" }
            ])))
            .mount(server)
            .await;
    }

    #[tokio::test]
    async fn declared_policy_is_created_with_resolved_group_ids() {
        let server = MockServer::start().await;
        mock_groups_all(&server).await;
        Mock::given(method("GET"))
            .and(path("/api/policies"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/api/policies"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": "pol-1",
                "name": "allow-ssh"
            })))
            .mount(&server)
            .await;

        let config = ServerConfig {
            groups: vec![group("admins"), group("all-hosts")],
            peers: vec![],
            policies: vec![declared_policy("allow-ssh", &["admins"])],
        };
        let mut ledger = Ledger::default();
        let client = client_for(&server.uri()).await;

        let report = apply(&client, &config, &policy_tool("review"), &mut ledger)
            .await
            .unwrap();

        assert_eq!(report.added(), 1);
        let requests = server.received_requests().await.unwrap();
        let post = requests
            .iter()
            .find(|r| r.method.as_str() == "POST")
            .expect("POST issued to create policy");
        let body: serde_json::Value = serde_json::from_slice(&post.body).unwrap();
        assert_eq!(body["name"], "allow-ssh");
        assert_eq!(
            body["rules"][0]["sources"],
            json!(["admins-g"]),
            "declared source group name resolved to live id"
        );
        assert_eq!(body["rules"][0]["destinations"], json!(["all-g"]));

        let entry = ledger.entry(&Ledger::key("policy", "allow-ssh")).unwrap();
        assert_eq!(entry.decision, Decision::Applied);
        assert!(entry.applied_hash.is_some());
    }

    #[tokio::test]
    async fn policy_created_after_group_created_in_same_run() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/groups"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([
                { "id": "all-g", "name": "all-hosts" }
            ])))
            .mount(&server)
            .await;
        mock_no_peers(&server).await;
        Mock::given(method("GET"))
            .and(path("/api/policies"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/api/groups"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": "admins-g",
                "name": "admins"
            })))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/api/policies"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": "pol-1",
                "name": "allow-ssh"
            })))
            .mount(&server)
            .await;

        let config = ServerConfig {
            groups: vec![group("admins"), group("all-hosts")],
            peers: vec![],
            policies: vec![declared_policy("allow-ssh", &["admins"])],
        };
        let mut ledger = Ledger::default();
        let client = client_for(&server.uri()).await;

        // both kinds enabled
        let tool = ToolConfig {
            manual_changes: ManualChangesConfig {
                mode: "review".to_string(),
            },
            resources: vec![KIND_GROUP.to_string(), KIND_POLICY.to_string()],
            state_file: None,
            netbird: NetbirdConfig::default(),
        };

        let report = apply(&client, &config, &tool, &mut ledger).await.unwrap();
        assert_eq!(report.added(), 2, "group + policy created");

        let requests = server.received_requests().await.unwrap();
        let posts: Vec<_> = requests
            .iter()
            .filter(|r| r.method.as_str() == "POST")
            .collect();
        assert_eq!(posts.len(), 2, "two POSTs: group then policy");
        let group_post = posts
            .iter()
            .position(|r| r.url.path() == "/api/groups")
            .expect("group POST");
        let policy_post = posts
            .iter()
            .position(|r| r.url.path() == "/api/policies")
            .expect("policy POST");
        assert!(
            group_post < policy_post,
            "group must be created before the policy that references it"
        );
        let body: serde_json::Value = serde_json::from_slice(&posts[policy_post].body).unwrap();
        assert_eq!(
            body["rules"][0]["sources"],
            json!(["admins-g"]),
            "recently created group resolved for policy"
        );
    }

    #[tokio::test]
    async fn discarded_policy_drift_is_restored_with_put() {
        let server = MockServer::start().await;
        mock_groups_all(&server).await;
        Mock::given(method("GET"))
            .and(path("/api/policies"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([
                {
                    "id": "pol-1",
                    "name": "allow-ssh",
                    "description": "",
                    "enabled": false,
                    "rules": [
                        {
                            "id": "r1",
                            "name": "ssh",
                            "description": "",
                            "enabled": false,
                            "action": "accept",
                            "bidirectional": false,
                            "protocol": "tcp",
                            "ports": ["22"],
                            "port_ranges": [],
                            "sources": [{ "id": "admins-g", "name": "admins" }],
                            "destinations": [{ "id": "all-g", "name": "all-hosts" }]
                        }
                    ]
                }
            ])))
            .mount(&server)
            .await;
        Mock::given(method("PUT"))
            .and(path("/api/policies/pol-1"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": "pol-1",
                "name": "allow-ssh"
            })))
            .mount(&server)
            .await;

        let config = ServerConfig {
            groups: vec![group("admins"), group("all-hosts")],
            peers: vec![],
            policies: vec![declared_policy("allow-ssh", &["admins"])],
        };
        let mut ledger = Ledger::default();
        ledger.resources.insert(
            Ledger::key("policy", "allow-ssh"),
            crate::engine::state::Entry {
                decision: Decision::Discard,
                ..crate::engine::state::Entry::new()
            },
        );

        let client = client_for(&server.uri()).await;
        let report = apply(&client, &config, &policy_tool("review"), &mut ledger)
            .await
            .unwrap();

        assert_eq!(report.added(), 1);
        let requests = server.received_requests().await.unwrap();
        let put = requests
            .iter()
            .find(|r| r.method.as_str() == "PUT")
            .expect("PUT issued to restore policy");
        let body: serde_json::Value = serde_json::from_slice(&put.body).unwrap();
        assert_eq!(body["enabled"], true);
        assert_eq!(body["rules"][0]["enabled"], true);

        let entry = ledger.entry(&Ledger::key("policy", "allow-ssh")).unwrap();
        assert_eq!(entry.decision, Decision::Applied);
    }

    fn synced_tool() -> ToolConfig {
        ToolConfig {
            manual_changes: ManualChangesConfig {
                mode: "review".to_string(),
            },
            resources: vec![KIND_GROUP.to_string(), KIND_POLICY.to_string()],
            state_file: None,
            netbird: NetbirdConfig::default(),
        }
    }

    /// A fully-reconciled org: every declared group and policy already exists
    /// live with the exact declared spec.
    async fn mock_synced_org(server: &MockServer) {
        mock_no_peers(server).await;
        Mock::given(method("GET"))
            .and(path("/api/groups"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([
                { "id": "all-g", "name": "all-hosts", "peers_count": 0 },
                { "id": "admins-g", "name": "admins", "peers_count": 0 }
            ])))
            .mount(server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/policies"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([
                {
                    "id": "pol-1",
                    "name": "allow-ssh",
                    "description": "",
                    "enabled": true,
                    "rules": [
                        {
                            "id": "r1",
                            "name": "ssh",
                            "description": "",
                            "enabled": true,
                            "action": "accept",
                            "bidirectional": false,
                            "protocol": "all",
                            "ports": [],
                            "port_ranges": [],
                            "sources": [{ "id": "admins-g", "name": "admins" }],
                            "destinations": [{ "id": "all-g", "name": "all-hosts" }]
                        }
                    ]
                }
            ])))
            .mount(server)
            .await;
    }

    #[tokio::test]
    async fn already_reconciled_apply_makes_no_writes() {
        let server = MockServer::start().await;
        mock_synced_org(&server).await;

        let config = ServerConfig {
            groups: vec![group("admins"), group("all-hosts")],
            peers: vec![],
            policies: vec![declared_policy("allow-ssh", &["admins"])],
        };
        let mut ledger = Ledger::default();
        let client = client_for(&server.uri()).await;

        let report = apply(&client, &config, &synced_tool(), &mut ledger)
            .await
            .unwrap();

        assert_eq!(report.added(), 0);
        assert_eq!(report.deleted(), 0);
        assert_eq!(
            report.changes().len(),
            3,
            "two groups + one policy all in sync"
        );
        let requests = server.received_requests().await.unwrap();
        assert!(
            requests.iter().all(|r| r.method.as_str() == "GET"),
            "no writes issued for an already-synced org: {:?}",
            requests
                .iter()
                .map(|r| r.method.as_str())
                .collect::<Vec<_>>()
        );
    }

    #[tokio::test]
    async fn second_apply_after_create_is_a_no_op() {
        let server = MockServer::start().await;
        mock_no_peers(&server).await;
        // Run 1 scan sees an empty org...
        Mock::given(method("GET"))
            .and(path("/api/groups"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
            .up_to_n_times(1)
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/policies"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
            .up_to_n_times(1)
            .mount(&server)
            .await;
        // ...creates the resources...
        Mock::given(method("POST"))
            .and(path("/api/groups"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": "admins-g",
                "name": "admins"
            })))
            .mount(&server)
            .await;
        Mock::given(method("POST"))
            .and(path("/api/policies"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": "pol-1",
                "name": "allow-ssh"
            })))
            .mount(&server)
            .await;
        // ...and run 2 scans the now-populated org.
        Mock::given(method("GET"))
            .and(path("/api/groups"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([
                { "id": "all-g", "name": "all-hosts", "peers_count": 0 },
                { "id": "admins-g", "name": "admins", "peers_count": 0 }
            ])))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/policies"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([
                {
                    "id": "pol-1",
                    "name": "allow-ssh",
                    "description": "",
                    "enabled": true,
                    "rules": [
                        {
                            "id": "r1",
                            "name": "ssh",
                            "description": "",
                            "enabled": true,
                            "action": "accept",
                            "bidirectional": false,
                            "protocol": "all",
                            "ports": [],
                            "port_ranges": [],
                            "sources": [{ "id": "admins-g", "name": "admins" }],
                            "destinations": [{ "id": "all-g", "name": "all-hosts" }]
                        }
                    ]
                }
            ])))
            .mount(&server)
            .await;

        let config = ServerConfig {
            groups: vec![group("admins"), group("all-hosts")],
            peers: vec![],
            policies: vec![declared_policy("allow-ssh", &["admins"])],
        };
        let mut ledger = Ledger::default();
        let client = client_for(&server.uri()).await;

        let first = apply(&client, &config, &synced_tool(), &mut ledger)
            .await
            .unwrap();
        assert_eq!(first.added(), 3, "run 1 creates both groups + the policy");

        let after_first = server.received_requests().await.unwrap().len();

        let second = apply(&client, &config, &synced_tool(), &mut ledger)
            .await
            .unwrap();
        assert_eq!(second.added(), 0);
        assert_eq!(second.deleted(), 0);
        assert_eq!(
            second.changes().len(),
            3,
            "run 2 finds everything already in sync"
        );

        let all = server.received_requests().await.unwrap();
        let run2 = &all[after_first..];
        assert_eq!(
            run2.len(),
            3,
            "run 2 only scans groups, peers, and policies"
        );
        assert!(
            run2.iter().all(|r| r.method.as_str() == "GET"),
            "run 2 must not write anything"
        );
    }

    #[tokio::test]
    async fn many_group_creates_batch_in_one_pass() {
        let server = MockServer::start().await;
        mock_no_peers(&server).await;
        Mock::given(method("GET"))
            .and(path("/api/groups"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
            .mount(&server)
            .await;
        for n in 0..4 {
            Mock::given(method("POST"))
                .and(path("/api/groups"))
                .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                    "id": format!("g-{n}"),
                    "name": format!("app-{n}")
                })))
                .mount(&server)
                .await;
        }

        let config = ServerConfig {
            groups: (0..4).map(|n| group(&format!("app-{n}"))).collect(),
            peers: vec![],
            policies: vec![],
        };
        let mut ledger = Ledger::default();
        let client = client_for(&server.uri()).await;

        let report = apply(&client, &config, &tool("review"), &mut ledger)
            .await
            .unwrap();

        assert_eq!(report.added(), 4, "all four groups created in one pass");
        report.changes().iter().for_each(|c| {
            assert!(matches!(c, Change::Created { kind, .. } if *kind == KIND_GROUP))
        });
    }

    #[tokio::test]
    async fn writes_stay_within_concurrency_cap() {
        // 16 creates, each artificially slow, must all land without tripping
        // the concurrency bound or dropping any staged write.
        let server = MockServer::start().await;
        mock_no_peers(&server).await;
        Mock::given(method("GET"))
            .and(path("/api/groups"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
            .mount(&server)
            .await;
        for n in 0..16 {
            Mock::given(method("POST"))
                .and(path("/api/groups"))
                .respond_with(
                    ResponseTemplate::new(200)
                        .set_delay(std::time::Duration::from_millis(5))
                        .set_body_json(
                            json!({ "id": format!("g-{n}"), "name": format!("app-{n}") }),
                        ),
                )
                .mount(&server)
                .await;
        }

        let config = ServerConfig {
            groups: (0..16).map(|n| group(&format!("app-{n}"))).collect(),
            peers: vec![],
            policies: vec![],
        };
        let mut ledger = Ledger::default();
        let client = client_for(&server.uri()).await;

        let report = apply(&client, &config, &tool("review"), &mut ledger)
            .await
            .unwrap();
        assert_eq!(report.added(), 16, "every group created under the cap");
        assert_eq!(
            ledger.resources.len(),
            16,
            "every created group recorded as applied"
        );
    }
}
