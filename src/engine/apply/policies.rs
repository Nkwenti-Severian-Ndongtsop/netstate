use std::future::Future;
use std::pin::Pin;

use crate::api::client::NetBirdClient;
use crate::api::policies::{PolicyRequest, PolicyRuleRequest};
use crate::config::server::ServerConfig;
use crate::engine::diff::ResourceStatus;
use crate::engine::kinds::KIND_POLICY;
use crate::engine::state::{
    now_epoch_secs, policy_spec_hash, Decision, HistoryEvent, Ledger, Origin,
};
use crate::errors::NetstateError;
use crate::resources::policy::declared_policy_spec;

use super::context::{
    record_deleted, resolve_manual_deleted, resolve_manual_modified, resolve_manual_new, Applier,
    BatchCtx, ResolvedAction, WriteOp, WriteOutcome,
};
use super::Change;

/// Applier for NetBird policies. Policies are applied after groups and posture
/// checks because they reference both.
pub(crate) struct PolicyApplier;

impl Applier for PolicyApplier {
    const KIND: &'static str = KIND_POLICY;

    fn plan(
        &self,
        ctx: &BatchCtx<'_>,
        status: &ResourceStatus,
        decision: Decision,
    ) -> Result<(Change, Option<Box<dyn WriteOp>>), NetstateError> {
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
                let request = build_policy_request(ctx, name)?;
                Ok((
                    Change::Created {
                        kind,
                        name: name.clone(),
                    },
                    Some(Box::new(CreatePolicyOp {
                        name: name.clone(),
                        request,
                    })),
                ))
            }
            ResourceStatus::ManualNew { name, .. } => {
                match resolve_manual_new(ctx.mode, decision) {
                    ResolvedAction::StdDelete if decision == Decision::Discard => {
                        let id = live_policy_id(ctx, name)?;
                        Ok((
                            Change::Deleted {
                                kind,
                                name: name.clone(),
                            },
                            Some(Box::new(DeletePolicyOp { id })),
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
                }
            }
            ResourceStatus::ManualModified { name, .. } => {
                match resolve_manual_modified(ctx.mode, decision) {
                    ResolvedAction::StdRestore => {
                        let id = live_policy_id(ctx, name)?;
                        let request = build_policy_request(ctx, name)?;
                        Ok((
                            Change::Restored {
                                kind,
                                name: name.clone(),
                            },
                            Some(Box::new(UpdatePolicyOp { id, request })),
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
                        let request = build_policy_request(ctx, name)?;
                        Ok((
                            Change::Restored {
                                kind,
                                name: name.clone(),
                            },
                            Some(Box::new(CreatePolicyOp {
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
                record_policy_applied(ctx.ledger, ctx.server, status.name());
            }
            WriteOutcome::Deleted => record_deleted(ctx.ledger, KIND_POLICY, status.name()),
        }
    }
}

fn live_policy_id(ctx: &BatchCtx<'_>, name: &str) -> Result<String, NetstateError> {
    ctx.scan
        .policy_id_by_name
        .get(name)
        .cloned()
        .ok_or_else(|| {
            NetstateError::Internal(format!("live policy '{name}' vanished during apply"))
        })
}

/// Build the API request that reproduces a declared policy.
///
/// Group and posture check names are resolved to live ids. When posture checks
/// are out of the managed scope, the live posture check ids are preserved so a
/// policy update never clears a field the user did not ask NetState to manage.
fn build_policy_request(ctx: &BatchCtx<'_>, name: &str) -> Result<PolicyRequest, NetstateError> {
    let policy = ctx
        .server
        .policies
        .iter()
        .find(|p| p.name == name)
        .ok_or_else(|| {
            NetstateError::Internal(format!("declared policy '{name}' vanished during apply"))
        })?;

    let source_posture_checks = if ctx.scan.posture_checks_managed {
        policy
            .source_posture_checks
            .iter()
            .map(|check| {
                ctx.posture_check_id_by_name
                    .get(check)
                    .cloned()
                    .ok_or_else(|| {
                        NetstateError::Unreconcilable(format!(
                            "policy '{name}' references posture check '{check}', which has \
                             no live id during apply. Resolve that posture check first \
                             (it may be pending or deleted)."
                        ))
                    })
            })
            .collect::<Result<Vec<_>, _>>()?
    } else {
        ctx.scan
            .live_policy_posture_checks
            .get(name)
            .cloned()
            .unwrap_or_default()
    };

    let rules = policy
        .rules
        .iter()
        .map(|rule| {
            let sources = resolve_groups(&rule.sources, ctx, name, &rule.name)?;
            let destinations = resolve_groups(&rule.destinations, ctx, name, &rule.name)?;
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
        source_posture_checks,
        rules,
    })
}

fn resolve_groups(
    names: &[String],
    ctx: &BatchCtx<'_>,
    policy: &str,
    rule: &str,
) -> Result<Vec<String>, NetstateError> {
    names
        .iter()
        .map(|group| {
            ctx.group_id_by_name.get(group).cloned().ok_or_else(|| {
                NetstateError::Internal(format!(
                    "policy '{policy}' rule '{rule}' references group '{group}' \
                     which has no live id during apply"
                ))
            })
        })
        .collect()
}

struct CreatePolicyOp {
    name: String,
    request: PolicyRequest,
}

impl WriteOp for CreatePolicyOp {
    fn run<'a>(
        &'a self,
        client: &'a NetBirdClient,
    ) -> Pin<Box<dyn Future<Output = Result<WriteOutcome, NetstateError>> + Send + 'a>> {
        Box::pin(async move {
            let created = client.create_policy(&self.request).await?;
            tracing::info!(policy = %self.name, id = %created.id, "created policy");
            Ok(WriteOutcome::Created {
                id: Some(created.id),
            })
        })
    }
}

struct UpdatePolicyOp {
    id: String,
    request: PolicyRequest,
}

impl WriteOp for UpdatePolicyOp {
    fn run<'a>(
        &'a self,
        client: &'a NetBirdClient,
    ) -> Pin<Box<dyn Future<Output = Result<WriteOutcome, NetstateError>> + Send + 'a>> {
        Box::pin(async move {
            let updated = client.update_policy(&self.id, &self.request).await?;
            tracing::info!(policy = %updated.name, "restored declared policy");
            Ok(WriteOutcome::Updated)
        })
    }
}

struct DeletePolicyOp {
    id: String,
}

impl WriteOp for DeletePolicyOp {
    fn run<'a>(
        &'a self,
        client: &'a NetBirdClient,
    ) -> Pin<Box<dyn Future<Output = Result<WriteOutcome, NetstateError>> + Send + 'a>> {
        Box::pin(async move {
            client.delete_policy(&self.id).await?;
            tracing::info!(policy_id = %self.id, "deleted policy");
            Ok(WriteOutcome::Deleted)
        })
    }
}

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
