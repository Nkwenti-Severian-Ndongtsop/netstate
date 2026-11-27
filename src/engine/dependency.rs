use std::collections::HashSet;

use super::{
    KIND_DNS_SETTINGS, KIND_GROUP, KIND_NAMESERVER_GROUP, KIND_NETWORK, KIND_PEER, KIND_POLICY,
    KIND_POSTURE_CHECK, KIND_SETUP_KEY,
};
use crate::config::server::ServerConfig;
use crate::errors::NetstateError;
use crate::resources::errors::ResourceError;
use crate::resources::names::validate_name;
use crate::resources::Resource;

/// Validate every declared resource before any network call is made.
///
/// This is the fail-fast gate behind both `plan` and `apply`: config errors
/// are caught here, with a fully-formed error message, before a single byte
/// is sent to the NetBird API. It covers:
///
/// 1. Field-level validation of every group, peer, and policy (via the
///    `Resource` trait).
/// 2. Duplicate names within each resource kind.
/// 3. The dependency graph: every `groups[].peers[]` member must resolve to a
///    peer declared in the `peers:` section; every policy rule source and
///    destination group must resolve to a group declared in the `groups:`
///    section.
///
/// Policy → Group references mean policy names may not collide with group or
/// peer names only within their own kind; the resolver checks each kind
/// separately.
pub fn validate_declarations(server: &ServerConfig) -> Result<(), NetstateError> {
    let group_names = collect_unique(&server.groups, KIND_GROUP)?;
    let peer_names = collect_unique(&server.peers, KIND_PEER)?;
    collect_unique(&server.policies, KIND_POLICY)?;
    let posture_check_names = collect_unique(&server.posture_checks, KIND_POSTURE_CHECK)?;
    collect_unique(&server.networks, KIND_NETWORK)?;
    collect_unique(&server.nameserver_groups, KIND_NAMESERVER_GROUP)?;
    collect_unique(&server.setup_keys, KIND_SETUP_KEY)?;

    for group in &server.groups {
        let mut members = HashSet::new();
        for member in &group.peers {
            validate_name(KIND_PEER, member)?;
            if !members.insert(member.clone()) {
                return Err(NetstateError::Resource(ResourceError::DuplicateName {
                    resource: format!("{} '{}' member", KIND_GROUP, group.name),
                    name: member.clone(),
                }));
            }
            if !peer_names_contains(&server.peers, member) {
                return Err(NetstateError::Resource(
                    ResourceError::UnresolvedReference {
                        resource: KIND_GROUP.to_string(),
                        resource_name: group.name.clone(),
                        referenced_kind: KIND_PEER.to_string(),
                        referenced_name: member.clone(),
                    },
                ));
            }
        }
    }

    for policy in &server.policies {
        for posture_name in &policy.source_posture_checks {
            if !posture_check_names.contains(posture_name) {
                return Err(NetstateError::Resource(
                    ResourceError::UnresolvedReference {
                        resource: KIND_POLICY.to_string(),
                        resource_name: policy.name.clone(),
                        referenced_kind: KIND_POSTURE_CHECK.to_string(),
                        referenced_name: posture_name.clone(),
                    },
                ));
            }
        }
        for rule in &policy.rules {
            for group_name in rule.sources.iter().chain(rule.destinations.iter()) {
                if !group_names.contains(group_name) {
                    return Err(NetstateError::Resource(
                        ResourceError::UnresolvedReference {
                            resource: KIND_POLICY.to_string(),
                            resource_name: policy.name.clone(),
                            referenced_kind: KIND_GROUP.to_string(),
                            referenced_name: group_name.clone(),
                        },
                    ));
                }
            }
        }
    }

    for network in &server.networks {
        for resource in &network.resources {
            for group_name in &resource.groups {
                if !group_names.contains(group_name) {
                    return Err(NetstateError::Resource(
                        ResourceError::UnresolvedReference {
                            resource: KIND_NETWORK.to_string(),
                            resource_name: network.name.clone(),
                            referenced_kind: KIND_GROUP.to_string(),
                            referenced_name: group_name.clone(),
                        },
                    ));
                }
            }
        }

        for router in &network.routers {
            if let Some(peer) = &router.peer {
                if !peer_names.contains(peer) {
                    return Err(NetstateError::Resource(
                        ResourceError::UnresolvedReference {
                            resource: KIND_NETWORK.to_string(),
                            resource_name: network.name.clone(),
                            referenced_kind: KIND_PEER.to_string(),
                            referenced_name: peer.clone(),
                        },
                    ));
                }
            }
            for group_name in &router.peer_groups {
                if !group_names.contains(group_name) {
                    return Err(NetstateError::Resource(
                        ResourceError::UnresolvedReference {
                            resource: KIND_NETWORK.to_string(),
                            resource_name: network.name.clone(),
                            referenced_kind: KIND_GROUP.to_string(),
                            referenced_name: group_name.clone(),
                        },
                    ));
                }
            }
        }
    }

    for group in &server.nameserver_groups {
        for distribution_group in &group.groups {
            if !group_names.contains(distribution_group) {
                return Err(NetstateError::Resource(
                    ResourceError::UnresolvedReference {
                        resource: KIND_NAMESERVER_GROUP.to_string(),
                        resource_name: group.name.clone(),
                        referenced_kind: KIND_GROUP.to_string(),
                        referenced_name: distribution_group.clone(),
                    },
                ));
            }
        }
    }

    if let Some(settings) = &server.dns_settings {
        settings.validate()?;
        for group in &settings.disabled_management_groups {
            if !group_names.contains(group) {
                return Err(NetstateError::Resource(
                    ResourceError::UnresolvedReference {
                        resource: KIND_DNS_SETTINGS.to_string(),
                        resource_name: "default".to_string(),
                        referenced_kind: KIND_GROUP.to_string(),
                        referenced_name: group.clone(),
                    },
                ));
            }
        }
    }

    for setup_key in &server.setup_keys {
        for group in &setup_key.auto_groups {
            if !group_names.contains(group) {
                return Err(NetstateError::Resource(
                    ResourceError::UnresolvedReference {
                        resource: KIND_SETUP_KEY.to_string(),
                        resource_name: setup_key.name.clone(),
                        referenced_kind: KIND_GROUP.to_string(),
                        referenced_name: group.clone(),
                    },
                ));
            }
        }
    }

    Ok(())
}

/// Field-level validation plus kind-wide duplicate detection.
fn collect_unique<T>(items: &[T], kind: &str) -> Result<HashSet<String>, NetstateError>
where
    T: Resource,
{
    let mut names = HashSet::new();
    for item in items {
        item.validate()?;
        let name = item.name().to_string();
        if !names.insert(name.clone()) {
            return Err(NetstateError::Resource(ResourceError::DuplicateName {
                resource: kind.to_string(),
                name,
            }));
        }
    }
    Ok(names)
}

fn peer_names_contains(peers: &[crate::resources::peer::Peer], name: &str) -> bool {
    peers.iter().any(|p| p.name == name)
}
