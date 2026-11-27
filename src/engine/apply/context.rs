use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use tokio::sync::Semaphore;
use tokio::task::JoinSet;

use crate::api::client::NetBirdClient;
use crate::config::server::ServerConfig;
use crate::config::tool::ManualChangeMode;
use crate::engine::diff::ResourceStatus;
use crate::engine::scan::Scan;
use crate::engine::state::{now_epoch_secs, Decision, HistoryEvent, Ledger, Origin};
use crate::errors::NetstateError;

use super::{ApplyReport, Change};

/// Maximum number of NetBird write operations issued concurrently within one
/// pass. The API documents no burst limit; 8 keeps big-org applies fast while
/// staying well clear of any per-minute throttling.
pub(crate) const MAX_CONCURRENT_WRITES: usize = 8;

/// Shared state for one apply run. Each resource applier reads from it and,
/// on commit, writes ids and ledger entries back into it.
pub(crate) struct BatchCtx<'a> {
    pub client: &'a NetBirdClient,
    pub server: &'a ServerConfig,
    pub scan: &'a Scan,
    pub mode: ManualChangeMode,
    pub ledger: &'a mut Ledger,
    /// Live group ids plus any groups created in this run.
    pub group_id_by_name: &'a mut HashMap<String, String>,
    /// Live peer name → id. Peers are never created by netstate.
    pub peer_id_by_name: &'a HashMap<String, String>,
    /// Live posture check ids plus any created in this run.
    pub posture_check_id_by_name: &'a mut HashMap<String, String>,
}

/// The observable result of one network write. `id` is set for creates that
/// need to feed a live id back into a dependency map (groups and posture
/// checks); policies ignore it.
pub(crate) enum WriteOutcome {
    Created { id: Option<String> },
    Updated,
    Deleted,
}

/// A single network write, decoupled from the resource kind. Resource modules
/// implement this for their own operation structs.
pub(crate) trait WriteOp: Send + Sync {
    fn run<'a>(
        &'a self,
        client: &'a NetBirdClient,
    ) -> Pin<Box<dyn Future<Output = Result<WriteOutcome, NetstateError>> + Send + 'a>>;
}

/// Per-resource apply behavior. Adding a resource means implementing this
/// trait in its own module and registering it in `apply()`.
pub(crate) trait Applier {
    const KIND: &'static str;

    fn plan(
        &self,
        ctx: &BatchCtx<'_>,
        status: &ResourceStatus,
        decision: Decision,
    ) -> Result<(Change, Option<Box<dyn WriteOp>>), NetstateError>;

    fn commit(&self, ctx: &mut BatchCtx<'_>, status: &ResourceStatus, outcome: &WriteOutcome);
}

/// One per-resource plan: the change to report and the batch slot holding its
/// write op, if any.
pub(crate) struct Planned {
    pub change: Change,
    pub op_slot: Option<usize>,
}

/// Non-API choices the apply engine can make for a status.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ResolvedAction {
    /// Do something concrete: delete a manual-new resource, restore declared.
    StdDelete,
    StdRestore,
    /// Leave the live state alone (keep-accepted, or nothing to do).
    None,
    /// Leave the live state alone until a human reviews it.
    Skip,
}

pub(crate) fn resolve_manual_new(mode: ManualChangeMode, decision: Decision) -> ResolvedAction {
    match (mode, decision) {
        (ManualChangeMode::Reject, _) => ResolvedAction::StdDelete,
        (_, Decision::Discard) => ResolvedAction::StdDelete,
        (_, Decision::Keep) => ResolvedAction::None,
        _ => ResolvedAction::Skip,
    }
}

pub(crate) fn resolve_manual_modified(
    mode: ManualChangeMode,
    decision: Decision,
) -> ResolvedAction {
    match (mode, decision) {
        (ManualChangeMode::Reject, _) => ResolvedAction::StdRestore,
        (_, Decision::Discard) => ResolvedAction::StdRestore,
        (_, Decision::Keep) => ResolvedAction::None,
        _ => ResolvedAction::Skip,
    }
}

pub(crate) fn resolve_manual_deleted(mode: ManualChangeMode, decision: Decision) -> ResolvedAction {
    match (mode, decision) {
        (ManualChangeMode::Reject, _) => ResolvedAction::StdRestore,
        (_, Decision::Discard) => ResolvedAction::StdRestore,
        (_, Decision::Keep) => ResolvedAction::None,
        _ => ResolvedAction::Skip,
    }
}

pub(crate) fn decision_for(ledger: &Ledger, kind: &str, name: &str) -> Decision {
    ledger
        .entry(&Ledger::key(kind, name))
        .map(|e| e.decision)
        .unwrap_or(Decision::Pending)
}

/// Run one resource pass: plan every status, execute the writes concurrently,
/// then commit the ledger and report in original status order.
pub(crate) async fn apply_batch<A: Applier>(
    ctx: &mut BatchCtx<'_>,
    applier: &A,
    statuses: &[ResourceStatus],
    report: &mut ApplyReport,
) -> Result<(), NetstateError> {
    let mut plans = Vec::with_capacity(statuses.len());
    let mut ops: Vec<(usize, Box<dyn WriteOp>)> = Vec::new();

    for status in statuses {
        let decision = decision_for(ctx.ledger, A::KIND, status.name());
        let (change, op) = applier.plan(ctx, status, decision)?;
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
        if let Some(slot) = plan.op_slot {
            let outcome = outcomes
                .get(&slot)
                .expect("every staged write must yield an outcome");
            applier.commit(ctx, status, outcome);
        }
        report.changes.push(plan.change.clone());
    }

    Ok(())
}

/// Execute staged writes concurrently, bounded by `MAX_CONCURRENT_WRITES`,
/// collecting results keyed by their original slot. The first failing write is
/// returned, dropping the batch and leaving the ledger untouched.
async fn run_writes(
    client: &NetBirdClient,
    ops: Vec<(usize, Box<dyn WriteOp>)>,
) -> Result<HashMap<usize, WriteOutcome>, NetstateError> {
    let semaphore = Arc::new(Semaphore::new(MAX_CONCURRENT_WRITES));
    let mut tasks = JoinSet::new();

    for (slot, op) in ops {
        let client = client.clone();
        let semaphore = semaphore.clone();
        tasks.spawn(async move {
            let _permit = semaphore.acquire_owned().await.expect("semaphore acquired");
            op.run(&client).await.map(|outcome| (slot, outcome))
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

/// Record that a resource was rejected and deleted.
pub(crate) fn record_deleted(ledger: &mut Ledger, kind: &str, name: &str) {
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
pub(crate) fn record_applied_spec(ledger: &mut Ledger, kind: &str, name: &str, hash: &str) {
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
