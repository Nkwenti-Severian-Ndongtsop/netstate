use std::future::Future;
use std::pin::Pin;

use crate::api::client::NetBirdClient;
use crate::api::setup_keys::{CreateSetupKeyRequest, UpdateSetupKeyRequest};
use crate::config::server::ServerConfig;
use crate::engine::diff::ResourceStatus;
use crate::engine::kinds::KIND_SETUP_KEY;
use crate::engine::state::{
    now_epoch_secs, setup_key_spec_hash, Decision, HistoryEvent, Ledger, Origin,
};
use crate::errors::NetstateError;
use crate::resources::setup_key::{declared_setup_key_spec, SetupKey};

use super::context::{
    record_deleted, resolve_manual_deleted, resolve_manual_modified, resolve_manual_new, Applier,
    BatchCtx, ResolvedAction, WriteOp, WriteOutcome,
};
use super::Change;

/// Applier for NetBird setup keys.
///
/// Security: the plaintext key is only returned when a key is created. It is
/// never written to the ledger or logs. Set `NETSTATE_SHOW_SETUP_KEYS=1` to
/// print it once to stderr during creation; otherwise retrieve it from the
/// NetBird dashboard.
pub(crate) struct SetupKeyApplier;

impl Applier for SetupKeyApplier {
    const KIND: &'static str = KIND_SETUP_KEY;

    fn plan(
        &self,
        ctx: &BatchCtx<'_>,
        status: &ResourceStatus,
        decision: Decision,
    ) -> Result<(Change, Option<Box<dyn WriteOp>>), NetstateError> {
        let kind = KIND_SETUP_KEY;
        tracing::debug!(kind, name = %status.name(), ?decision, "planning setup key apply");
        match status {
            ResourceStatus::InSync { name, .. } => Ok((
                Change::Unchanged {
                    kind,
                    name: name.clone(),
                },
                None,
            )),
            ResourceStatus::DeclaredNew { name, .. } => {
                let request = build_create_request(ctx, name)?;
                Ok((
                    Change::Created {
                        kind,
                        name: name.clone(),
                    },
                    Some(Box::new(CreateSetupKeyOp {
                        name: name.clone(),
                        request,
                    })),
                ))
            }
            ResourceStatus::ManualNew { name, .. } => {
                match resolve_manual_new(ctx.mode, decision) {
                    ResolvedAction::StdDelete if decision == Decision::Discard => {
                        let id = live_id(ctx, name)?;
                        Ok((
                            Change::Deleted {
                                kind,
                                name: name.clone(),
                            },
                            Some(Box::new(DeleteSetupKeyOp { id })),
                        ))
                    }
                    ResolvedAction::StdDelete => {
                        tracing::warn!(
                            setup_key = %name,
                            "manual setup key left in place (reject mode does not delete enrollment tokens)"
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
                }
            }
            ResourceStatus::ManualModified { name, .. } => {
                match resolve_manual_modified(ctx.mode, decision) {
                    ResolvedAction::StdRestore => {
                        let id = live_id(ctx, name)?;
                        let request = build_update_request(ctx, name)?;
                        Ok((
                            Change::Restored {
                                kind,
                                name: name.clone(),
                            },
                            Some(Box::new(UpdateSetupKeyOp { id, request })),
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
                        let request = build_create_request(ctx, name)?;
                        Ok((
                            Change::Restored {
                                kind,
                                name: name.clone(),
                            },
                            Some(Box::new(CreateSetupKeyOp {
                                name: name.clone(),
                                request,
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
        match outcome {
            WriteOutcome::Created { .. } | WriteOutcome::Updated => {
                record_applied(ctx.ledger, ctx.server, status.name());
            }
            WriteOutcome::Deleted => record_deleted(ctx.ledger, KIND_SETUP_KEY, status.name()),
        }
    }
}

fn declared<'a>(server: &'a ServerConfig, name: &str) -> Result<&'a SetupKey, NetstateError> {
    server
        .setup_keys
        .iter()
        .find(|key| key.name == name)
        .ok_or_else(|| NetstateError::Internal(format!("declared setup key '{name}' vanished")))
}

fn live_id(ctx: &BatchCtx<'_>, name: &str) -> Result<String, NetstateError> {
    ctx.scan
        .setup_key_id_by_name
        .get(name)
        .cloned()
        .ok_or_else(|| {
            NetstateError::Internal(format!("live setup key '{name}' vanished during apply"))
        })
}

fn group_ids(ctx: &BatchCtx<'_>, key: &SetupKey) -> Result<Vec<String>, NetstateError> {
    key.auto_groups
        .iter()
        .map(|group| {
            ctx.group_id_by_name.get(group).cloned().ok_or_else(|| {
                NetstateError::Internal(format!(
                    "setup key '{}' references group '{group}' which has no live id during apply",
                    key.name
                ))
            })
        })
        .collect()
}

fn build_create_request(
    ctx: &BatchCtx<'_>,
    name: &str,
) -> Result<CreateSetupKeyRequest, NetstateError> {
    let key = declared(ctx.server, name)?;
    Ok(CreateSetupKeyRequest {
        name: key.name.clone(),
        key_type: key.key_type.as_str().to_string(),
        expires_in: key.expires_in,
        auto_groups: group_ids(ctx, key)?,
        usage_limit: key.usage_limit,
        ephemeral: key.ephemeral,
        allow_extra_dns_labels: key.allow_extra_dns_labels,
    })
}

fn build_update_request(
    ctx: &BatchCtx<'_>,
    name: &str,
) -> Result<UpdateSetupKeyRequest, NetstateError> {
    let key = declared(ctx.server, name)?;
    Ok(UpdateSetupKeyRequest {
        revoked: key.revoked,
        auto_groups: group_ids(ctx, key)?,
    })
}

fn show_secret() -> bool {
    matches!(
        std::env::var("NETSTATE_SHOW_SETUP_KEYS").as_deref(),
        Ok("1") | Ok("true") | Ok("TRUE")
    )
}

struct CreateSetupKeyOp {
    name: String,
    request: CreateSetupKeyRequest,
}

impl WriteOp for CreateSetupKeyOp {
    fn run<'a>(
        &'a self,
        client: &'a NetBirdClient,
    ) -> Pin<Box<dyn Future<Output = Result<WriteOutcome, NetstateError>> + Send + 'a>> {
        Box::pin(async move {
            let created = client.create_setup_key(&self.request).await?;
            tracing::info!(
                setup_key = %self.name,
                id = %created.setup_key.id,
                "created setup key"
            );
            if show_secret() {
                eprintln!(
                    "\nCreated setup key '{}': {}\n\
                     Store it now - NetState never persists it and it will not be shown again.\n",
                    self.name, created.key
                );
            } else {
                tracing::info!(
                    setup_key = %self.name,
                    "secret not printed; set NETSTATE_SHOW_SETUP_KEYS=1 to show it once, \
                     or retrieve it from the NetBird dashboard"
                );
            }
            Ok(WriteOutcome::Created {
                id: Some(created.setup_key.id),
            })
        })
    }
}

struct UpdateSetupKeyOp {
    id: String,
    request: UpdateSetupKeyRequest,
}

impl WriteOp for UpdateSetupKeyOp {
    fn run<'a>(
        &'a self,
        client: &'a NetBirdClient,
    ) -> Pin<Box<dyn Future<Output = Result<WriteOutcome, NetstateError>> + Send + 'a>> {
        Box::pin(async move {
            client.update_setup_key(&self.id, &self.request).await?;
            tracing::info!(setup_key_id = %self.id, "restored declared setup key");
            Ok(WriteOutcome::Updated)
        })
    }
}

struct DeleteSetupKeyOp {
    id: String,
}

impl WriteOp for DeleteSetupKeyOp {
    fn run<'a>(
        &'a self,
        client: &'a NetBirdClient,
    ) -> Pin<Box<dyn Future<Output = Result<WriteOutcome, NetstateError>> + Send + 'a>> {
        Box::pin(async move {
            client.delete_setup_key(&self.id).await?;
            tracing::info!(setup_key_id = %self.id, "deleted setup key");
            Ok(WriteOutcome::Deleted)
        })
    }
}

fn record_applied(ledger: &mut Ledger, server: &ServerConfig, name: &str) {
    let key = server
        .setup_keys
        .iter()
        .find(|key| key.name == name)
        .expect("declared setup key vanished during apply bookkeeping");
    let hash = setup_key_spec_hash(&declared_setup_key_spec(key));
    let key = Ledger::key(KIND_SETUP_KEY, name);
    let entry = ledger.entry_mut_or_default(&key);
    entry.declared_hash = Some(hash.clone());
    entry.applied_hash = Some(hash);
    entry.origin = Origin::Declared;
    entry.decision = Decision::Applied;
    entry.history.push(HistoryEvent {
        at: now_epoch_secs(),
        event: "apply".to_string(),
        detail: "applied declared setup key".to_string(),
    });
}
