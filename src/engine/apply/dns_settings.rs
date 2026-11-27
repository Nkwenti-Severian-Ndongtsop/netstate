use std::future::Future;
use std::pin::Pin;

use crate::api::client::NetBirdClient;
use crate::api::dns_settings::DnsSettingsBody;
use crate::config::server::ServerConfig;
use crate::engine::diff::ResourceStatus;
use crate::engine::kinds::KIND_DNS_SETTINGS;
use crate::engine::state::{
    dns_settings_spec_hash, now_epoch_secs, Decision, HistoryEvent, Ledger, Origin,
};
use crate::errors::NetstateError;
use crate::resources::dns_settings::{declared_dns_settings_spec, DnsSettings};

use super::context::{
    resolve_manual_deleted, resolve_manual_modified, Applier, BatchCtx, ResolvedAction, WriteOp,
    WriteOutcome,
};
use super::Change;

/// Applier for the account-level DNS settings singleton. Applied after groups
/// because the disabled-management list references group ids.
pub(crate) struct DnsSettingsApplier;

impl Applier for DnsSettingsApplier {
    const KIND: &'static str = KIND_DNS_SETTINGS;

    fn plan(
        &self,
        ctx: &BatchCtx<'_>,
        status: &ResourceStatus,
        decision: Decision,
    ) -> Result<(Change, Option<Box<dyn WriteOp>>), NetstateError> {
        let kind = KIND_DNS_SETTINGS;
        let name = status.name();
        match status {
            ResourceStatus::InSync { .. } => Ok((
                Change::Unchanged {
                    kind,
                    name: name.to_string(),
                },
                None,
            )),
            ResourceStatus::DeclaredNew { .. } => {
                let request = build_request(ctx)?;
                Ok((
                    Change::Restored {
                        kind,
                        name: name.to_string(),
                    },
                    Some(Box::new(UpdateDnsSettingsOp { request })),
                ))
            }
            ResourceStatus::ManualNew { .. } => Ok((
                Change::KeptManual {
                    kind,
                    name: name.to_string(),
                },
                None,
            )),
            ResourceStatus::ManualModified { .. } => {
                match resolve_manual_modified(ctx.mode, decision) {
                    ResolvedAction::StdRestore => {
                        let request = build_request(ctx)?;
                        Ok((
                            Change::Restored {
                                kind,
                                name: name.to_string(),
                            },
                            Some(Box::new(UpdateDnsSettingsOp { request })),
                        ))
                    }
                    ResolvedAction::None => Ok((
                        Change::KeptManual {
                            kind,
                            name: name.to_string(),
                        },
                        None,
                    )),
                    ResolvedAction::Skip => Ok((
                        Change::SkippedPending {
                            kind,
                            name: name.to_string(),
                        },
                        None,
                    )),
                    ResolvedAction::StdDelete => Ok((
                        Change::Deleted {
                            kind,
                            name: name.to_string(),
                        },
                        None,
                    )),
                }
            }
            ResourceStatus::ManualDeleted { .. } => {
                match resolve_manual_deleted(ctx.mode, decision) {
                    ResolvedAction::StdRestore => {
                        let request = build_request(ctx)?;
                        Ok((
                            Change::Restored {
                                kind,
                                name: name.to_string(),
                            },
                            Some(Box::new(UpdateDnsSettingsOp { request })),
                        ))
                    }
                    ResolvedAction::None => Ok((
                        Change::KeptManual {
                            kind,
                            name: name.to_string(),
                        },
                        None,
                    )),
                    ResolvedAction::Skip => Ok((
                        Change::SkippedPending {
                            kind,
                            name: name.to_string(),
                        },
                        None,
                    )),
                    ResolvedAction::StdDelete => Ok((
                        Change::Deleted {
                            kind,
                            name: name.to_string(),
                        },
                        None,
                    )),
                }
            }
        }
    }

    fn commit(&self, ctx: &mut BatchCtx<'_>, _status: &ResourceStatus, outcome: &WriteOutcome) {
        if matches!(
            outcome,
            WriteOutcome::Created { .. } | WriteOutcome::Updated
        ) {
            record_applied(ctx.ledger, ctx.server);
        }
    }
}

fn declared(server: &ServerConfig) -> Result<&DnsSettings, NetstateError> {
    server.dns_settings.as_ref().ok_or_else(|| {
        NetstateError::Internal("declared dns_settings vanished during apply".into())
    })
}

fn build_request(ctx: &BatchCtx<'_>) -> Result<DnsSettingsBody, NetstateError> {
    let settings = declared(ctx.server)?;
    let groups = settings
        .disabled_management_groups
        .iter()
        .map(|group| {
            ctx.group_id_by_name.get(group).cloned().ok_or_else(|| {
                NetstateError::Internal(format!(
                    "dns_settings references group '{group}' which has no live id during apply"
                ))
            })
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(DnsSettingsBody {
        disabled_management_groups: groups,
    })
}

struct UpdateDnsSettingsOp {
    request: DnsSettingsBody,
}

impl WriteOp for UpdateDnsSettingsOp {
    fn run<'a>(
        &'a self,
        client: &'a NetBirdClient,
    ) -> Pin<Box<dyn Future<Output = Result<WriteOutcome, NetstateError>> + Send + 'a>> {
        Box::pin(async move {
            client.update_dns_settings(&self.request).await?;
            tracing::info!("applied declared DNS settings");
            Ok(WriteOutcome::Updated)
        })
    }
}

fn record_applied(ledger: &mut Ledger, server: &ServerConfig) {
    let settings = server
        .dns_settings
        .as_ref()
        .expect("declared dns_settings vanished during apply bookkeeping");
    let hash = dns_settings_spec_hash(&declared_dns_settings_spec(settings));
    let key = Ledger::key(KIND_DNS_SETTINGS, "default");
    let entry = ledger.entry_mut_or_default(&key);
    entry.declared_hash = Some(hash.clone());
    entry.applied_hash = Some(hash);
    entry.origin = Origin::Declared;
    entry.decision = Decision::Applied;
    entry.history.push(HistoryEvent {
        at: now_epoch_secs(),
        event: "apply".to_string(),
        detail: "applied declared DNS settings".to_string(),
    });
}
