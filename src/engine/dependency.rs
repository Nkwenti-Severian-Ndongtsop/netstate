use std::collections::HashSet;

use super::{KIND_GROUP, KIND_PEER, KIND_POLICY};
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
    collect_unique(&server.groups, KIND_GROUP)?;
    collect_unique(&server.peers, KIND_PEER)?;
    let group_names = collect_unique(&server.groups, KIND_GROUP)?;
    collect_unique(&server.policies, KIND_POLICY)?;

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
            policies: vec![],
        };
        assert!(validate_declarations(&cfg).is_ok());
    }

    #[test]
    fn resolved_membership_validates() {
        let cfg = ServerConfig {
            groups: vec![group("prod", &["web-01", "web-02"])],
            peers: vec![peer("web-01"), peer("web-02")],
            policies: vec![],
        };
        assert!(validate_declarations(&cfg).is_ok());
    }

    #[test]
    fn unresolved_peer_reference_fails() {
        let cfg = ServerConfig {
            groups: vec![group("prod", &["web-01"])],
            peers: vec![],
            policies: vec![],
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
            policies: vec![],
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
            policies: vec![],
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
            policies: vec![],
        };
        let err = validate_declarations(&cfg).unwrap_err();
        assert!(matches!(
            err,
            NetstateError::Resource(ResourceError::InvalidName { .. })
        ));
    }

    fn rule(name: &str, sources: &[&str], destinations: &[&str]) -> crate::resources::policy::Rule {
        crate::resources::policy::Rule {
            name: name.to_string(),
            description: String::new(),
            enabled: true,
            action: crate::resources::policy::PolicyAction::Accept,
            bidirectional: false,
            protocol: crate::resources::policy::PolicyProtocol::All,
            ports: vec![],
            port_ranges: vec![],
            sources: sources.iter().map(|s| s.to_string()).collect(),
            destinations: destinations.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn policy(
        name: &str,
        rules: Vec<crate::resources::policy::Rule>,
    ) -> crate::resources::policy::Policy {
        crate::resources::policy::Policy {
            name: name.to_string(),
            description: String::new(),
            enabled: true,
            rules,
            source_file: None,
        }
    }

    #[test]
    fn valid_policy_references_validate() {
        let cfg = ServerConfig {
            groups: vec![group("admins", &[]), group("prod", &[])],
            peers: vec![],
            policies: vec![policy(
                "allow-ssh",
                vec![rule("ssh", &["admins"], &["prod"])],
            )],
        };
        assert!(validate_declarations(&cfg).is_ok());
    }

    #[test]
    fn unresolved_policy_group_reference_fails() {
        let cfg = ServerConfig {
            groups: vec![group("admins", &[])],
            peers: vec![],
            policies: vec![policy(
                "allow-ssh",
                vec![rule("ssh", &["admins"], &["prod"])],
            )],
        };
        let err = validate_declarations(&cfg).unwrap_err();
        assert!(matches!(
            err,
            NetstateError::Resource(ResourceError::UnresolvedReference {
                resource,
                resource_name,
                referenced_kind,
                referenced_name,
            }) if resource == "policy"
                && resource_name == "allow-ssh"
                && referenced_kind == "group"
                && referenced_name == "prod"
        ));
    }
}
