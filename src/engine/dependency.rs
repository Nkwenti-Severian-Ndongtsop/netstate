use std::collections::HashSet;

use super::{KIND_GROUP, KIND_PEER};
use crate::config::server::ServerConfig;
use crate::errors::NetstateError;
use crate::resources::errors::ResourceError;
use crate::resources::names::validate_name;

/// Validate every declared resource before any network call is made.
///
/// This is the fail-fast gate behind both `plan` and `apply`: config errors
/// are caught here, with a fully-formed error message, before a single byte
/// is sent to the NetBird API. It covers:
///
/// 1. Field-level validation of every group and peer.
/// 2. Duplicate names within each resource kind.
/// 3. The dependency graph: every `groups[].peers[]` member must resolve to a
///    peer declared in the `peers:` section.
///
/// The graph is intentionally simple right now (Group → Peer, one edge type).
/// When Policy lands in v0.4 the same entry point will grow Policy → Group and
/// Policy → Peer edges; the resolver stays explicit and dependency-free until
/// the graph is large enough to justify a library like `petgraph`.
pub fn validate_declarations(server: &ServerConfig) -> Result<(), NetstateError> {
    let mut group_names = HashSet::new();
    for group in &server.groups {
        group.validate()?;
        if !group_names.insert(group.name.clone()) {
            return Err(NetstateError::Resource(ResourceError::DuplicateName {
                resource: KIND_GROUP.to_string(),
                name: group.name.clone(),
            }));
        }
    }

    let mut peer_names = HashSet::new();
    for peer in &server.peers {
        peer.validate()?;
        if !peer_names.insert(peer.name.clone()) {
            return Err(NetstateError::Resource(ResourceError::DuplicateName {
                resource: KIND_PEER.to_string(),
                name: peer.name.clone(),
            }));
        }
    }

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
            if !peer_names.contains(member) {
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

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resources::group::Group;
    use crate::resources::peer::Peer;

    fn group(name: &str, peers: &[&str]) -> Group {
        Group {
            name: name.to_string(),
            description: String::new(),
            peers: peers.iter().map(|s| s.to_string()).collect(),
            source_file: None,
        }
    }

    fn peer(name: &str) -> Peer {
        Peer {
            name: name.to_string(),
            description: String::new(),
            source_file: None,
        }
    }

    #[test]
    fn empty_config_validates() {
        let cfg = ServerConfig {
            groups: vec![],
            peers: vec![],
        };
        assert!(validate_declarations(&cfg).is_ok());
    }

    #[test]
    fn resolved_membership_validates() {
        let cfg = ServerConfig {
            groups: vec![group("prod", &["web-01", "web-02"])],
            peers: vec![peer("web-01"), peer("web-02")],
        };
        assert!(validate_declarations(&cfg).is_ok());
    }

    #[test]
    fn unresolved_peer_reference_fails() {
        let cfg = ServerConfig {
            groups: vec![group("prod", &["web-01"])],
            peers: vec![],
        };
        let err = validate_declarations(&cfg).unwrap_err();
        assert!(matches!(
            err,
            NetstateError::Resource(ResourceError::UnresolvedReference {
                resource,
                resource_name,
                referenced_kind,
                referenced_name,
            }) if resource == "group"
                && resource_name == "prod"
                && referenced_kind == "peer"
                && referenced_name == "web-01"
        ));
    }

    #[test]
    fn duplicate_peer_name_fails() {
        let cfg = ServerConfig {
            groups: vec![],
            peers: vec![peer("web-01"), peer("web-01")],
        };
        let err = validate_declarations(&cfg).unwrap_err();
        assert!(matches!(
            err,
            NetstateError::Resource(ResourceError::DuplicateName { ref resource, .. })
                if resource == "peer"
        ));
    }

    #[test]
    fn duplicate_group_member_fails() {
        let cfg = ServerConfig {
            groups: vec![group("prod", &["web-01", "web-01"])],
            peers: vec![peer("web-01")],
        };
        let err = validate_declarations(&cfg).unwrap_err();
        assert!(matches!(
            err,
            NetstateError::Resource(ResourceError::DuplicateName { .. })
        ));
    }

    #[test]
    fn invalid_peer_reference_name_fails() {
        let cfg = ServerConfig {
            groups: vec![group("prod", &["has space"])],
            peers: vec![],
        };
        let err = validate_declarations(&cfg).unwrap_err();
        assert!(matches!(
            err,
            NetstateError::Resource(ResourceError::InvalidName { .. })
        ));
    }
}
