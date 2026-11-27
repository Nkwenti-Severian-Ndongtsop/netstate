use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;

use crate::api::client::NetBirdClient;
use crate::api::networks::{
    LiveNetwork, NetworkRequest, NetworkResourceDto, NetworkResourceRequest, NetworkRouterDto,
    NetworkRouterRequest,
};
use crate::config::server::ServerConfig;
use crate::engine::diff::ResourceStatus;
use crate::engine::kinds::KIND_NETWORK;
use crate::engine::state::{
    network_spec_hash, now_epoch_secs, Decision, HistoryEvent, Ledger, Origin,
};
use crate::errors::NetstateError;
use crate::resources::network::{
    declared_network_spec, Network, NetworkResource, NetworkResourceSpec, NetworkRouter,
    NetworkRouterSpec,
};

use super::context::{
    record_deleted, resolve_manual_deleted, resolve_manual_modified, resolve_manual_new, Applier,
    BatchCtx, ResolvedAction, WriteOp, WriteOutcome,
};
use super::Change;

/// Applier for NetBird networks, including their nested resources and routers.
///
/// A network is reconciled as one unit: the network itself, then its address
/// resources, then its routers. Groups are applied before networks, so any
/// group created in this run already has an id available here.
pub(crate) struct NetworkApplier;

impl Applier for NetworkApplier {
    const KIND: &'static str = KIND_NETWORK;

    fn plan(
        &self,
        ctx: &BatchCtx<'_>,
        status: &ResourceStatus,
        decision: Decision,
    ) -> Result<(Change, Option<Box<dyn WriteOp>>), NetstateError> {
        let kind = KIND_NETWORK;
        tracing::debug!(kind, name = %status.name(), ?decision, "planning network apply");
        match status {
            ResourceStatus::InSync { name, .. } => Ok((
                Change::Unchanged {
                    kind,
                    name: name.clone(),
                },
                None,
            )),
            ResourceStatus::DeclaredNew { name, .. } => {
                let network = declared_network(ctx.server, name)?;
                let (resources, routers) = build_nested_ops(ctx, network, None)?;
                Ok((
                    Change::Created {
                        kind,
                        name: name.clone(),
                    },
                    Some(Box::new(NetworkOp::Create {
                        network: network_request(network),
                        resources,
                        routers,
                    })),
                ))
            }
            ResourceStatus::ManualNew { name, .. } => {
                match resolve_manual_new(ctx.mode, decision) {
                    ResolvedAction::StdDelete if decision == Decision::Discard => {
                        let id = live_network_id(ctx, name)?;
                        Ok((
                            Change::Deleted {
                                kind,
                                name: name.clone(),
                            },
                            Some(Box::new(NetworkOp::Delete { id })),
                        ))
                    }
                    ResolvedAction::StdDelete => {
                        tracing::warn!(
                            network = %name,
                            "manual network left in place (reject mode does not delete manual networks)"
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
                        let network = declared_network(ctx.server, name)?;
                        let id = live_network_id(ctx, name)?;
                        let live = live_network(ctx.scan, name);
                        let (resources, routers) = build_nested_ops(ctx, network, live)?;
                        Ok((
                            Change::Restored {
                                kind,
                                name: name.clone(),
                            },
                            Some(Box::new(NetworkOp::Update {
                                id,
                                network: network_request(network),
                                resources,
                                routers,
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
                        let network = declared_network(ctx.server, name)?;
                        let (resources, routers) = build_nested_ops(ctx, network, None)?;
                        Ok((
                            Change::Restored {
                                kind,
                                name: name.clone(),
                            },
                            Some(Box::new(NetworkOp::Create {
                                network: network_request(network),
                                resources,
                                routers,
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
                record_network_applied(ctx.ledger, ctx.server, status.name());
            }
            WriteOutcome::Deleted => record_deleted(ctx.ledger, KIND_NETWORK, status.name()),
        }
    }
}

fn declared_network<'a>(
    server: &'a ServerConfig,
    name: &str,
) -> Result<&'a Network, NetstateError> {
    server
        .networks
        .iter()
        .find(|network| network.name == name)
        .ok_or_else(|| {
            NetstateError::Internal(format!("declared network '{name}' vanished during apply"))
        })
}

fn live_network<'a>(scan: &'a crate::engine::scan::Scan, name: &str) -> Option<&'a LiveNetwork> {
    scan.live_networks
        .iter()
        .find(|network| network.network.name == name)
}

fn live_network_id(ctx: &BatchCtx<'_>, name: &str) -> Result<String, NetstateError> {
    ctx.scan
        .network_id_by_name
        .get(name)
        .cloned()
        .ok_or_else(|| {
            NetstateError::Internal(format!("live network '{name}' vanished during apply"))
        })
}

fn network_request(network: &Network) -> NetworkRequest {
    NetworkRequest {
        name: network.name.clone(),
        description: network.description.clone(),
    }
}

/// A nested write for one network.
enum ResourceOp {
    Create(NetworkResourceRequest),
    Update {
        id: String,
        request: NetworkResourceRequest,
    },
    Delete {
        id: String,
    },
}

enum RouterOp {
    Create(NetworkRouterRequest),
    Update {
        id: String,
        request: NetworkRouterRequest,
    },
    Delete {
        id: String,
    },
}

/// Plan the nested resource and router writes for a declared network.
///
/// `live` is `None` when the network is being created (or re-created): every
/// declared child becomes a create and there is nothing to delete. When live
/// state exists, declared children are updated/created and live-only children
/// are deleted, which is the `discard`/restore path.
fn build_nested_ops(
    ctx: &BatchCtx<'_>,
    network: &Network,
    live: Option<&LiveNetwork>,
) -> Result<(Vec<ResourceOp>, Vec<RouterOp>), NetstateError> {
    let declared = declared_network_spec(network);
    let group_names_by_id = invert(ctx.group_id_by_name);
    let peer_names_by_id = invert(ctx.peer_id_by_name);

    let live_resources: HashMap<&str, &NetworkResourceDto> = live
        .map(|l| l.resources.iter().map(|r| (r.name.as_str(), r)).collect())
        .unwrap_or_default();
    let live_resource_specs: HashMap<&str, NetworkResourceSpec> = live
        .map(|l| {
            l.resources
                .iter()
                .map(|r| (r.name.as_str(), live_resource_spec(r, &group_names_by_id)))
                .collect()
        })
        .unwrap_or_default();

    let declared_resource_specs: HashMap<&str, &NetworkResourceSpec> = declared
        .resources
        .iter()
        .map(|r| (r.name.as_str(), r))
        .collect();

    let mut resource_ops = Vec::new();
    let mut declared_resource_names = std::collections::HashSet::new();

    for resource in &network.resources {
        declared_resource_names.insert(resource.name.as_str());
        let spec = declared_resource_specs
            .get(resource.name.as_str())
            .expect("declared resource spec must exist");
        let request = resource_request(ctx, network, resource)?;
        match live_resources.get(resource.name.as_str()) {
            Some(dto) => {
                let live_spec = live_resource_specs
                    .get(resource.name.as_str())
                    .expect("live resource spec must exist");
                if *live_spec != **spec {
                    resource_ops.push(ResourceOp::Update {
                        id: dto.id.clone(),
                        request,
                    });
                }
            }
            None => resource_ops.push(ResourceOp::Create(request)),
        }
    }

    for (name, dto) in live_resources {
        if !declared_resource_names.contains(name) {
            resource_ops.push(ResourceOp::Delete { id: dto.id.clone() });
        }
    }

    let live_routers: HashMap<String, &NetworkRouterDto> = live
        .map(|l| {
            l.routers
                .iter()
                .map(|r| {
                    (
                        live_router_spec(r, &group_names_by_id, &peer_names_by_id).identity(),
                        r,
                    )
                })
                .collect()
        })
        .unwrap_or_default();

    let mut router_ops = Vec::new();
    let mut declared_router_ids = std::collections::HashSet::new();

    for router in &network.routers {
        let spec = declared_router_spec(router);
        let identity = spec.identity();
        declared_router_ids.insert(identity.clone());
        let request = router_request(ctx, network, router)?;
        match live_routers.get(&identity) {
            Some(dto) => {
                let live_spec = live_router_spec(dto, &group_names_by_id, &peer_names_by_id);
                if live_spec != spec {
                    router_ops.push(RouterOp::Update {
                        id: dto.id.clone(),
                        request,
                    });
                }
            }
            None => router_ops.push(RouterOp::Create(request)),
        }
    }

    for (identity, dto) in live_routers {
        if !declared_router_ids.contains(&identity) {
            router_ops.push(RouterOp::Delete { id: dto.id.clone() });
        }
    }

    Ok((resource_ops, router_ops))
}

fn resource_request(
    ctx: &BatchCtx<'_>,
    network: &Network,
    resource: &NetworkResource,
) -> Result<NetworkResourceRequest, NetstateError> {
    let groups = resource
        .groups
        .iter()
        .map(|group| {
            ctx.group_id_by_name.get(group).cloned().ok_or_else(|| {
                NetstateError::Internal(format!(
                    "network '{}' resource '{}' references group '{}' which has no live id during apply",
                    network.name, resource.name, group
                ))
            })
        })
        .collect::<Result<Vec<_>, _>>()?;

    Ok(NetworkResourceRequest {
        name: resource.name.clone(),
        description: resource.description.clone(),
        address: resource.address.clone(),
        enabled: resource.enabled,
        groups,
    })
}

fn router_request(
    ctx: &BatchCtx<'_>,
    network: &Network,
    router: &NetworkRouter,
) -> Result<NetworkRouterRequest, NetstateError> {
    let peer = match &router.peer {
        Some(peer) => Some(ctx.peer_id_by_name.get(peer).cloned().ok_or_else(|| {
            NetstateError::Internal(format!(
                "network '{}' router references peer '{}' which has no live id during apply",
                network.name, peer
            ))
        })?),
        None => None,
    };

    let peer_groups = router
        .peer_groups
        .iter()
        .map(|group| {
            ctx.group_id_by_name.get(group).cloned().ok_or_else(|| {
                NetstateError::Internal(format!(
                    "network '{}' router references group '{}' which has no live id during apply",
                    network.name, group
                ))
            })
        })
        .collect::<Result<Vec<_>, _>>()?;

    Ok(NetworkRouterRequest {
        peer,
        peer_groups,
        metric: router.metric,
        masquerade: router.masquerade,
        enabled: router.enabled,
    })
}

fn declared_router_spec(router: &NetworkRouter) -> NetworkRouterSpec {
    let mut peer_groups = router.peer_groups.clone();
    peer_groups.sort();
    NetworkRouterSpec {
        peer: router.peer.clone(),
        peer_groups,
        metric: router.metric,
        masquerade: router.masquerade,
        enabled: router.enabled,
    }
}

fn live_resource_spec(
    dto: &NetworkResourceDto,
    group_names_by_id: &HashMap<String, String>,
) -> NetworkResourceSpec {
    let mut groups: Vec<String> = dto
        .groups
        .iter()
        .map(|g| {
            if g.name.is_empty() {
                group_names_by_id
                    .get(&g.id)
                    .cloned()
                    .unwrap_or_else(|| g.id.clone())
            } else {
                g.name.clone()
            }
        })
        .collect();
    groups.sort();

    NetworkResourceSpec {
        name: dto.name.clone(),
        description: dto.description.clone(),
        address: dto.address.clone(),
        enabled: dto.enabled,
        groups,
    }
}

fn live_router_spec(
    dto: &NetworkRouterDto,
    group_names_by_id: &HashMap<String, String>,
    peer_names_by_id: &HashMap<String, String>,
) -> NetworkRouterSpec {
    let peer = dto.peer.as_deref().filter(|p| !p.is_empty()).map(|id| {
        peer_names_by_id
            .get(id)
            .cloned()
            .unwrap_or_else(|| id.to_string())
    });
    let mut peer_groups: Vec<String> = if peer.is_some() {
        Vec::new()
    } else {
        dto.peer_groups
            .iter()
            .map(|id| {
                group_names_by_id
                    .get(id)
                    .cloned()
                    .unwrap_or_else(|| id.clone())
            })
            .collect()
    };
    peer_groups.sort();

    NetworkRouterSpec {
        peer,
        peer_groups,
        metric: dto.metric,
        masquerade: dto.masquerade,
        enabled: dto.enabled,
    }
}

fn invert(map: &HashMap<String, String>) -> HashMap<String, String> {
    map.iter().map(|(k, v)| (v.clone(), k.clone())).collect()
}

enum NetworkOp {
    Create {
        network: NetworkRequest,
        resources: Vec<ResourceOp>,
        routers: Vec<RouterOp>,
    },
    Update {
        id: String,
        network: NetworkRequest,
        resources: Vec<ResourceOp>,
        routers: Vec<RouterOp>,
    },
    Delete {
        id: String,
    },
}

impl WriteOp for NetworkOp {
    fn run<'a>(
        &'a self,
        client: &'a NetBirdClient,
    ) -> Pin<Box<dyn Future<Output = Result<WriteOutcome, NetstateError>> + Send + 'a>> {
        Box::pin(async move {
            match self {
                NetworkOp::Create {
                    network,
                    resources,
                    routers,
                } => {
                    let created = client.create_network(network).await?;
                    tracing::info!(network = %created.name, id = %created.id, "created network");
                    apply_nested(client, &created.id, resources, routers).await?;
                    Ok(WriteOutcome::Created {
                        id: Some(created.id),
                    })
                }
                NetworkOp::Update {
                    id,
                    network,
                    resources,
                    routers,
                } => {
                    client.update_network(id, network).await?;
                    apply_nested(client, id, resources, routers).await?;
                    tracing::info!(network = %network.name, "restored declared network");
                    Ok(WriteOutcome::Updated)
                }
                NetworkOp::Delete { id } => {
                    client.delete_network(id).await?;
                    tracing::info!(network_id = %id, "deleted network");
                    Ok(WriteOutcome::Deleted)
                }
            }
        })
    }
}

async fn apply_nested(
    client: &NetBirdClient,
    network_id: &str,
    resources: &[ResourceOp],
    routers: &[RouterOp],
) -> Result<(), NetstateError> {
    for op in resources {
        match op {
            ResourceOp::Create(request) => {
                let created = client.create_network_resource(network_id, request).await?;
                tracing::info!(
                    network_id,
                    resource = %created.name,
                    id = %created.id,
                    "created network resource"
                );
            }
            ResourceOp::Update { id, request } => {
                client
                    .update_network_resource(network_id, id, request)
                    .await?;
                tracing::info!(network_id, resource = %request.name, "updated network resource");
            }
            ResourceOp::Delete { id } => {
                client.delete_network_resource(network_id, id).await?;
                tracing::info!(network_id, resource_id = %id, "deleted network resource");
            }
        }
    }

    for op in routers {
        match op {
            RouterOp::Create(request) => {
                let created = client.create_network_router(network_id, request).await?;
                tracing::info!(network_id, router_id = %created.id, "created network router");
            }
            RouterOp::Update { id, request } => {
                client
                    .update_network_router(network_id, id, request)
                    .await?;
                tracing::info!(network_id, router_id = %id, "updated network router");
            }
            RouterOp::Delete { id } => {
                client.delete_network_router(network_id, id).await?;
                tracing::info!(network_id, router_id = %id, "deleted network router");
            }
        }
    }

    Ok(())
}

fn record_network_applied(ledger: &mut Ledger, server: &ServerConfig, name: &str) {
    let network = server
        .networks
        .iter()
        .find(|network| network.name == name)
        .expect("declared network vanished during apply bookkeeping");
    let hash = network_spec_hash(&declared_network_spec(network));
    let key = Ledger::key(KIND_NETWORK, name);
    let entry = ledger.entry_mut_or_default(&key);
    entry.declared_hash = Some(hash.clone());
    entry.applied_hash = Some(hash);
    entry.origin = Origin::Declared;
    entry.decision = Decision::Applied;
    entry.history.push(HistoryEvent {
        at: now_epoch_secs(),
        event: "apply".to_string(),
        detail: "applied declared network".to_string(),
    });
}
