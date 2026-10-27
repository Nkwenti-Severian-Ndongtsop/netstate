use std::future::Future;
use std::pin::Pin;

use crate::api::client::NetBirdClient;
use crate::api::posture_checks::PostureCheckRequest;
use crate::config::server::ServerConfig;
use crate::engine::diff::ResourceStatus;
use crate::engine::kinds::KIND_POSTURE_CHECK;
use crate::engine::state::{
    now_epoch_secs, posture_check_spec_hash, Decision, HistoryEvent, Ledger, Origin,
};
use crate::errors::NetstateError;
use crate::resources::posture_check::PostureCheck;

use super::context::{
    record_deleted, resolve_manual_deleted, resolve_manual_modified, resolve_manual_new, Applier,
    BatchCtx, ResolvedAction, WriteOp, WriteOutcome,
};
use super::Change;

/// Applier for NetBird posture checks. Posture checks are applied before
/// policies because a policy may reference them.
pub(crate) struct PostureCheckApplier;

impl Applier for PostureCheckApplier {
    const KIND: &'static str = KIND_POSTURE_CHECK;

    fn plan(
        &self,
        ctx: &BatchCtx<'_>,
        status: &ResourceStatus,
        decision: Decision,
    ) -> Result<(Change, Option<Box<dyn WriteOp>>), NetstateError> {
        let kind = KIND_POSTURE_CHECK;
        tracing::debug!(kind, name = %status.name(), ?decision, "planning posture check apply");
        match status {
            ResourceStatus::InSync { name, .. } => Ok((
                Change::Unchanged {
                    kind,
                    name: name.clone(),
                },
                None,
            )),
            ResourceStatus::DeclaredNew { name, .. } => {
                let check = declared_posture_check(ctx.server, name)?;
                Ok((
                    Change::Created {
                        kind,
                        name: name.clone(),
                    },
                    Some(Box::new(CreatePostureCheckOp {
                        name: name.clone(),
                        request: posture_check_request(check),
                    })),
                ))
            }
            ResourceStatus::ManualNew { name, .. } => {
                match resolve_manual_new(ctx.mode, decision) {
                    ResolvedAction::StdDelete => {
                        let id = live_posture_check_id(ctx, name)?;
                        Ok((
                            Change::Deleted {
                                kind,
                                name: name.clone(),
                            },
                            Some(Box::new(DeletePostureCheckOp { id })),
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
                        let check = declared_posture_check(ctx.server, name)?;
                        let id = live_posture_check_id(ctx, name)?;
                        Ok((
                            Change::Restored {
                                kind,
                                name: name.clone(),
                            },
                            Some(Box::new(UpdatePostureCheckOp {
                                id,
                                request: posture_check_request(check),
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
                        let check = declared_posture_check(ctx.server, name)?;
                        Ok((
                            Change::Restored {
                                kind,
                                name: name.clone(),
                            },
                            Some(Box::new(CreatePostureCheckOp {
                                name: name.clone(),
                                request: posture_check_request(check),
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
                ctx.posture_check_id_by_name
                    .insert(name.to_string(), id.clone());
                record_posture_check_applied(ctx.ledger, ctx.server, name);
            }
            WriteOutcome::Updated => record_posture_check_applied(ctx.ledger, ctx.server, name),
            WriteOutcome::Deleted => record_deleted(ctx.ledger, KIND_POSTURE_CHECK, name),
            _ => unreachable!("posture check write returned an unexpected outcome"),
        }
    }
}

fn declared_posture_check<'a>(
    server: &'a ServerConfig,
    name: &str,
) -> Result<&'a PostureCheck, NetstateError> {
    server
        .posture_checks
        .iter()
        .find(|check| check.name == name)
        .ok_or_else(|| {
            NetstateError::Internal(format!(
                "declared posture check '{name}' vanished during apply"
            ))
        })
}

fn live_posture_check_id(ctx: &BatchCtx<'_>, name: &str) -> Result<String, NetstateError> {
    ctx.posture_check_id_by_name
        .get(name)
        .cloned()
        .ok_or_else(|| {
            NetstateError::Internal(format!("live posture check '{name}' vanished during apply"))
        })
}

fn posture_check_request(check: &PostureCheck) -> PostureCheckRequest {
    PostureCheckRequest {
        name: check.name.clone(),
        description: check.description.clone(),
        checks: check.checks.clone(),
    }
}

struct CreatePostureCheckOp {
    name: String,
    request: PostureCheckRequest,
}

impl WriteOp for CreatePostureCheckOp {
    fn run<'a>(
        &'a self,
        client: &'a NetBirdClient,
    ) -> Pin<Box<dyn Future<Output = Result<WriteOutcome, NetstateError>> + Send + 'a>> {
        Box::pin(async move {
            let created = client.create_posture_check(&self.request).await?;
            tracing::info!(
                posture_check = %self.name,
                id = %created.id,
                "created posture check"
            );
            Ok(WriteOutcome::Created {
                id: Some(created.id),
            })
        })
    }
}

struct UpdatePostureCheckOp {
    id: String,
    request: PostureCheckRequest,
}

impl WriteOp for UpdatePostureCheckOp {
    fn run<'a>(
        &'a self,
        client: &'a NetBirdClient,
    ) -> Pin<Box<dyn Future<Output = Result<WriteOutcome, NetstateError>> + Send + 'a>> {
        Box::pin(async move {
            let updated = client.update_posture_check(&self.id, &self.request).await?;
            tracing::info!(
                posture_check = %updated.name,
                "restored declared posture check"
            );
            Ok(WriteOutcome::Updated)
        })
    }
}

struct DeletePostureCheckOp {
    id: String,
}

impl WriteOp for DeletePostureCheckOp {
    fn run<'a>(
        &'a self,
        client: &'a NetBirdClient,
    ) -> Pin<Box<dyn Future<Output = Result<WriteOutcome, NetstateError>> + Send + 'a>> {
        Box::pin(async move {
            client.delete_posture_check(&self.id).await?;
            tracing::info!(posture_check_id = %self.id, "deleted posture check");
            Ok(WriteOutcome::Deleted)
        })
    }
}

fn record_posture_check_applied(ledger: &mut Ledger, server: &ServerConfig, name: &str) {
    let check = server
        .posture_checks
        .iter()
        .find(|c| c.name == name)
        .expect("declared posture check vanished during apply bookkeeping");
    let hash = posture_check_spec_hash(&check.checks);
    let key = Ledger::key(KIND_POSTURE_CHECK, name);
    let entry = ledger.entry_mut_or_default(&key);
    entry.declared_hash = Some(hash.clone());
    entry.applied_hash = Some(hash);
    entry.origin = Origin::Declared;
    entry.decision = Decision::Applied;
    entry.history.push(HistoryEvent {
        at: now_epoch_secs(),
        event: "apply".to_string(),
        detail: "applied declared posture check".to_string(),
    });
}
