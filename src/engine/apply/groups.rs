use std::future::Future;
use std::pin::Pin;

use crate::api::client::NetBirdClient;
use crate::api::groups::GroupRequest;
use crate::config::server::ServerConfig;
use crate::engine::diff::ResourceStatus;
use crate::engine::kinds::KIND_GROUP;
use crate::engine::state::{
    group_spec_hash, now_epoch_secs, Decision, HistoryEvent, Ledger, Origin,
};
use crate::errors::NetstateError;

use super::context::{
    record_applied_spec, record_deleted, resolve_manual_deleted, resolve_manual_modified,
    resolve_manual_new, Applier, BatchCtx, ResolvedAction, WriteOp, WriteOutcome,
};
use super::Change;

/// Applier for NetBird groups. Groups are applied before policies because
/// policies reference group ids.
pub(crate) struct GroupApplier;

impl Applier for GroupApplier {
    const KIND: &'static str = KIND_GROUP;

    fn plan(
        &self,
        ctx: &BatchCtx<'_>,
        status: &ResourceStatus,
        decision: Decision,
    ) -> Result<(Change, Option<Box<dyn WriteOp>>), NetstateError> {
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
                let group = declared_group(ctx.server, name)?;
                let member_ids = membership_ids(ctx, name)?;
                Ok((
                    Change::Created {
                        kind,
                        name: name.clone(),
                    },
                    Some(Box::new(CreateGroupOp {
                        name: name.clone(),
                        request: GroupRequest {
                            name: group.name.clone(),
                            peers: member_ids,
                        },
                    })),
                ))
            }
            ResourceStatus::ManualNew { name, .. } => {
                match resolve_manual_new(ctx.mode, decision) {
                    ResolvedAction::StdDelete => {
                        let id = live_group_id(ctx, name)?;
                        Ok((
                            Change::Deleted {
                                kind,
                                name: name.clone(),
                            },
                            Some(Box::new(DeleteGroupOp { id })),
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
                }
            }
            ResourceStatus::ManualModified { name, .. } => {
                match resolve_manual_modified(ctx.mode, decision) {
                    ResolvedAction::StdRestore => {
                        let group = declared_group(ctx.server, name)?;
                        let id = live_group_id(ctx, name)?;
                        let member_ids = membership_ids(ctx, name)?;
                        Ok((
                            Change::Restored {
                                kind,
                                name: name.clone(),
                            },
                            Some(Box::new(UpdateGroupOp {
                                id,
                                request: GroupRequest {
                                    name: group.name.clone(),
                                    peers: member_ids,
                                },
                            })),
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
                        let group = declared_group(ctx.server, name)?;
                        let member_ids = membership_ids(ctx, name)?;
                        Ok((
                            Change::Restored {
                                kind,
                                name: name.clone(),
                            },
                            Some(Box::new(CreateGroupOp {
                                name: name.clone(),
                                request: GroupRequest {
                                    name: group.name.clone(),
                                    peers: member_ids,
                                },
                            })),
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

    fn commit(&self, ctx: &mut BatchCtx<'_>, status: &ResourceStatus, outcome: &WriteOutcome) {
        let name = status.name();
        match outcome {
            WriteOutcome::Created { id: Some(id) } => {
                ctx.group_id_by_name.insert(name.to_string(), id.clone());
                record_group_created(ctx.ledger, ctx.server, name);
            }
            WriteOutcome::Updated => record_group_restored(ctx.ledger, ctx.server, name),
            WriteOutcome::Deleted => record_deleted(ctx.ledger, KIND_GROUP, name),
            _ => unreachable!("group write returned an unexpected outcome"),
        }
    }
}

fn declared_group<'a>(
    server: &'a ServerConfig,
    name: &str,
) -> Result<&'a crate::resources::group::Group, NetstateError> {
    server
        .groups
        .iter()
        .find(|group| group.name == name)
        .ok_or_else(|| {
            NetstateError::Internal(format!("declared group '{name}' vanished during apply"))
        })
}

fn live_group_id(ctx: &BatchCtx<'_>, name: &str) -> Result<String, NetstateError> {
    ctx.group_id_by_name.get(name).cloned().ok_or_else(|| {
        NetstateError::Internal(format!("live group '{name}' vanished during apply"))
    })
}

/// Map a declared group's member peers to their live API ids.
fn membership_ids(ctx: &BatchCtx<'_>, name: &str) -> Result<Vec<String>, NetstateError> {
    let group = declared_group(ctx.server, name)?;
    group
        .peers
        .iter()
        .map(|peer| {
            ctx.scan.peer_id_by_name.get(peer).cloned().ok_or_else(|| {
                NetstateError::Internal(format!(
                    "declared peer '{peer}' of group '{name}' missing from live scan"
                ))
            })
        })
        .collect()
}

struct CreateGroupOp {
    name: String,
    request: GroupRequest,
}

impl WriteOp for CreateGroupOp {
    fn run<'a>(
        &'a self,
        client: &'a NetBirdClient,
    ) -> Pin<Box<dyn Future<Output = Result<WriteOutcome, NetstateError>> + Send + 'a>> {
        Box::pin(async move {
            let created = client.create_group(&self.request).await?;
            tracing::info!(group = %self.name, id = %created.id, "created group");
            Ok(WriteOutcome::Created {
                id: Some(created.id),
            })
        })
    }
}

struct UpdateGroupOp {
    id: String,
    request: GroupRequest,
}

impl WriteOp for UpdateGroupOp {
    fn run<'a>(
        &'a self,
        client: &'a NetBirdClient,
    ) -> Pin<Box<dyn Future<Output = Result<WriteOutcome, NetstateError>> + Send + 'a>> {
        Box::pin(async move {
            let updated = client.update_group(&self.id, &self.request).await?;
            tracing::info!(group = %updated.name, "restored declared group membership");
            Ok(WriteOutcome::Updated)
        })
    }
}

struct DeleteGroupOp {
    id: String,
}

impl WriteOp for DeleteGroupOp {
    fn run<'a>(
        &'a self,
        client: &'a NetBirdClient,
    ) -> Pin<Box<dyn Future<Output = Result<WriteOutcome, NetstateError>> + Send + 'a>> {
        Box::pin(async move {
            client.delete_group(&self.id).await?;
            tracing::info!(group_id = %self.id, "deleted group");
            Ok(WriteOutcome::Deleted)
        })
    }
}

fn record_group_created(ledger: &mut Ledger, server: &ServerConfig, name: &str) {
    let group = declared_group(server, name).expect("declared group vanished during bookkeeping");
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

fn record_group_restored(ledger: &mut Ledger, server: &ServerConfig, name: &str) {
    let group = declared_group(server, name).expect("declared group vanished during bookkeeping");
    record_applied_spec(
        ledger,
        KIND_GROUP,
        name,
        &group_spec_hash(&group.name, &group.peers),
    );
}
