use std::collections::HashMap;

use crate::api::networks::LiveNetwork;
use crate::engine::state::Ledger;
use crate::resources::network::{declared_network_spec, Network, NetworkRouterSpec, NetworkSpec};

use super::ResourceStatus;

/// Classify every declared + live network. Declared networks come first (in
/// config order), then live-only networks in API order.
///
/// `group_names_by_id` and `peer_names_by_id` resolve the ids returned inside
/// routers back to the names used in the declaration. Unknown ids are kept
/// as-is so a dashboard-created reference still shows up as drift rather than
/// being silently dropped.
pub fn classify_networks(
    declared: &[Network],
    live: &[LiveNetwork],
    group_names_by_id: &HashMap<String, String>,
    peer_names_by_id: &HashMap<String, String>,
    ledger: &Ledger,
) -> Vec<ResourceStatus> {
    let kind = crate::resources::KIND_NETWORK;
    let mut result = Vec::new();

    let mut live_by_name: HashMap<&str, &LiveNetwork> = HashMap::new();
    for network in live {
        live_by_name.insert(&network.network.name, network);
    }

    for network in declared {
        match live_by_name.remove(network.name.as_str()) {
            None => {
                let previously_applied = ledger
                    .entry(&Ledger::key(kind, &network.name))
                    .is_some_and(|e| e.has_applied());
                if previously_applied {
                    tracing::debug!(
                        network = %network.name,
                        "classified manual_deleted (declared + previously applied, missing live)"
                    );
                    result.push(ResourceStatus::ManualDeleted {
                        kind,
                        name: network.name.clone(),
                    });
                } else {
                    tracing::debug!(network = %network.name, "classified declared_new");
                    result.push(ResourceStatus::DeclaredNew {
                        kind,
                        name: network.name.clone(),
                    });
                }
            }
            Some(live_network) => {
                let declared_spec = declared_network_spec(network);
                let live_spec =
                    live_network_spec(live_network, group_names_by_id, peer_names_by_id);
                if declared_spec == live_spec {
                    tracing::debug!(network = %network.name, "classified in_sync");
                    result.push(ResourceStatus::InSync {
                        kind,
                        name: network.name.clone(),
                    });
                } else {
                    tracing::debug!(
                        network = %network.name,
                        "classified manual_modified (declared spec differs from live)"
                    );
                    result.push(ResourceStatus::ManualModified {
                        kind,
                        name: network.name.clone(),
                        declared: summarize_network_spec(&declared_spec),
                        live: summarize_network_spec(&live_spec),
                    });
                }
            }
        }
    }

    for name in live_by_name.into_keys().map(ToString::to_string) {
        tracing::debug!(network = %name, "classified manual_new (live but not declared)");
        result.push(ResourceStatus::ManualNew { kind, name });
    }

    result
}

/// Build the canonical spec for a live network.
pub fn live_network_spec(
    live: &LiveNetwork,
    group_names_by_id: &HashMap<String, String>,
    peer_names_by_id: &HashMap<String, String>,
) -> NetworkSpec {
    let mut resources: Vec<crate::resources::network::NetworkResourceSpec> = live
        .resources
        .iter()
        .map(|r| {
            let mut groups: Vec<String> = r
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

            crate::resources::network::NetworkResourceSpec {
                name: r.name.clone(),
                description: r.description.clone(),
                address: r.address.clone(),
                enabled: r.enabled,
                groups,
            }
        })
        .collect();
    resources.sort_by(|a, b| a.name.cmp(&b.name));

    let mut routers: Vec<NetworkRouterSpec> = live
        .routers
        .iter()
        .map(|r| {
            // The API can echo a single peer into both fields. Prefer `peer`
            // when present so declared and live identities agree.
            let peer = r.peer.as_deref().filter(|p| !p.is_empty()).map(|id| {
                peer_names_by_id
                    .get(id)
                    .cloned()
                    .unwrap_or_else(|| id.to_string())
            });
            let mut peer_groups: Vec<String> = if peer.is_some() {
                Vec::new()
            } else {
                r.peer_groups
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
                metric: r.metric,
                masquerade: r.masquerade,
                enabled: r.enabled,
            }
        })
        .collect();
    routers.sort_by_key(|router| router.identity());

    NetworkSpec {
        description: live.network.description.clone(),
        resources,
        routers,
    }
}

/// Human-readable, deterministic summary of a network spec for plan output.
pub fn summarize_network_spec(spec: &NetworkSpec) -> Vec<String> {
    let mut out = Vec::new();
    if !spec.description.is_empty() {
        out.push(format!("description: {}", spec.description));
    }
    for resource in &spec.resources {
        out.push(format!(
            "resource {} = {} (groups: {}){}",
            resource.name,
            resource.address,
            resource.groups.join(","),
            if resource.enabled { "" } else { " [disabled]" }
        ));
    }
    for router in &spec.routers {
        let target = match (&router.peer, router.peer_groups.is_empty()) {
            (Some(peer), true) => format!("peer {peer}"),
            (None, false) => format!("groups [{}]", router.peer_groups.join(",")),
            _ => "invalid".to_string(),
        };
        out.push(format!(
            "router {target} metric {} masquerade {}{}",
            router.metric,
            router.masquerade,
            if router.enabled { "" } else { " [disabled]" }
        ));
    }
    if out.is_empty() {
        out.push("<empty network>".to_string());
    }
    out
}
