use std::future::Future;
use std::pin::Pin;

use crate::api::client::NetBirdClient;
use crate::api::nameserver_groups::NameserverGroupRequest;
use crate::config::server::ServerConfig;
use crate::engine::diff::ResourceStatus;
use crate::engine::kinds::KIND_NAMESERVER_GROUP;
use crate::engine::state::{
    nameserver_group_spec_hash, now_epoch_secs, Decision, HistoryEvent, Ledger, Origin,
};
use crate::errors::NetstateError;
use crate::resources::nameserver_group::{declared_nameserver_group_spec, NameserverGroup};

use super::context::{
    record_deleted, resolve_manual_deleted, resolve_manual_modified, resolve_manual_new, Applier,
    BatchCtx, ResolvedAction, WriteOp, WriteOutcome,
};
use super::Change;

/// Applier for NetBird DNS nameserver groups. Applied after groups because the
/// request references distribution group ids.
pub(crate) struct NameserverGroupApplier;

impl Applier for NameserverGroupApplier {
    const KIND: &'static str = KIND_NAMESERVER_GROUP;

    fn plan(
        &self,
        ctx: &BatchCtx<'_>,
        status: &ResourceStatus,
        decision: Decision,
    ) -> Result<(Change, Option<Box<dyn WriteOp>>), NetstateError> {
        let kind = KIND_NAMESERVER_GROUP;
        tracing::debug!(kind, name = %status.name(), ?decision, "planning nameserver group apply");
        match status {
            ResourceStatus::InSync { name, .. } => Ok((
                Change::Unchanged {
                    kind,
                    name: name.clone(),
                },
                None,
            )),
            ResourceStatus::DeclaredNew { name, .. } => {
                let request = build_request(ctx, name)?;
                Ok((
                    Change::Created {
                        kind,
                        name: name.clone(),
                    },
                    Some(Box::new(CreateNameserverGroupOp {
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
                            Some(Box::new(DeleteNameserverGroupOp { id })),
                        ))
                    }
                    ResolvedAction::StdDelete => {
                        tracing::warn!(
                            nameserver_group = %name,
                            "manual nameserver group left in place (reject mode does not delete manual DNS configuration)"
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
                        let request = build_request(ctx, name)?;
                        Ok((
                            Change::Restored {
                                kind,
                                name: name.clone(),
                            },
                            Some(Box::new(UpdateNameserverGroupOp { id, request })),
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
                        let request = build_request(ctx, name)?;
                        Ok((
                            Change::Restored {
                                kind,
                                name: name.clone(),
                            },
                            Some(Box::new(CreateNameserverGroupOp {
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
            WriteOutcome::Deleted => {
                record_deleted(ctx.ledger, KIND_NAMESERVER_GROUP, status.name())
            }
        }
    }
}

fn declared_group<'a>(
    server: &'a ServerConfig,
    name: &str,
) -> Result<&'a NameserverGroup, NetstateError> {
    server
        .nameserver_groups
        .iter()
        .find(|group| group.name == name)
        .ok_or_else(|| {
            NetstateError::Internal(format!(
                "declared nameserver group '{name}' vanished during apply"
            ))
        })
}

fn live_id(ctx: &BatchCtx<'_>, name: &str) -> Result<String, NetstateError> {
    ctx.scan
        .nameserver_group_id_by_name
        .get(name)
        .cloned()
        .ok_or_else(|| {
            NetstateError::Internal(format!(
                "live nameserver group '{name}' vanished during apply"
            ))
        })
}

fn build_request(ctx: &BatchCtx<'_>, name: &str) -> Result<NameserverGroupRequest, NetstateError> {
    let group = declared_group(ctx.server, name)?;
    let groups = group
        .groups
        .iter()
        .map(|group_name| {
            ctx.group_id_by_name
                .get(group_name)
                .cloned()
                .ok_or_else(|| {
                    NetstateError::Internal(format!(
                        "nameserver group '{name}' references group '{group_name}' which has no live id during apply"
                    ))
                })
        })
        .collect::<Result<Vec<_>, _>>()?;

    Ok(NameserverGroupRequest {
        name: group.name.clone(),
        description: group.description.clone(),
        nameservers: group.nameservers.clone(),
        enabled: group.enabled,
        groups,
        primary: group.primary,
        domains: group.domains.clone(),
        search_domains_enabled: group.search_domains_enabled,
    })
}

struct CreateNameserverGroupOp {
    name: String,
    request: NameserverGroupRequest,
}

impl WriteOp for CreateNameserverGroupOp {
    fn run<'a>(
        &'a self,
        client: &'a NetBirdClient,
    ) -> Pin<Box<dyn Future<Output = Result<WriteOutcome, NetstateError>> + Send + 'a>> {
        Box::pin(async move {
            let created = client.create_nameserver_group(&self.request).await?;
            tracing::info!(
                nameserver_group = %self.name,
                id = %created.id,
                "created nameserver group"
            );
            Ok(WriteOutcome::Created {
                id: Some(created.id),
            })
        })
    }
}

struct UpdateNameserverGroupOp {
    id: String,
    request: NameserverGroupRequest,
}

impl WriteOp for UpdateNameserverGroupOp {
    fn run<'a>(
        &'a self,
        client: &'a NetBirdClient,
    ) -> Pin<Box<dyn Future<Output = Result<WriteOutcome, NetstateError>> + Send + 'a>> {
        Box::pin(async move {
            client
                .update_nameserver_group(&self.id, &self.request)
                .await?;
            tracing::info!(
                nameserver_group = %self.request.name,
                "restored declared nameserver group"
            );
            Ok(WriteOutcome::Updated)
        })
    }
}

struct DeleteNameserverGroupOp {
    id: String,
}

impl WriteOp for DeleteNameserverGroupOp {
    fn run<'a>(
        &'a self,
        client: &'a NetBirdClient,
    ) -> Pin<Box<dyn Future<Output = Result<WriteOutcome, NetstateError>> + Send + 'a>> {
        Box::pin(async move {
            client.delete_nameserver_group(&self.id).await?;
            tracing::info!(nameserver_group_id = %self.id, "deleted nameserver group");
            Ok(WriteOutcome::Deleted)
        })
    }
}

fn record_applied(ledger: &mut Ledger, server: &ServerConfig, name: &str) {
    let group = server
        .nameserver_groups
        .iter()
        .find(|group| group.name == name)
        .expect("declared nameserver group vanished during apply bookkeeping");
    let hash = nameserver_group_spec_hash(&declared_nameserver_group_spec(group));
    let key = Ledger::key(KIND_NAMESERVER_GROUP, name);
    let entry = ledger.entry_mut_or_default(&key);
    entry.declared_hash = Some(hash.clone());
    entry.applied_hash = Some(hash);
    entry.origin = Origin::Declared;
    entry.decision = Decision::Applied;
    entry.history.push(HistoryEvent {
        at: now_epoch_secs(),
        event: "apply".to_string(),
        detail: "applied declared nameserver group".to_string(),
    });
}
