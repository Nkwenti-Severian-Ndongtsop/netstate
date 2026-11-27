use std::collections::HashSet;
use std::net::IpAddr;

use serde::{Deserialize, Serialize};

use crate::resources::errors::ResourceError;
use crate::resources::names::validate_name;
use crate::resources::{Resource, KIND_GROUP, KIND_NETWORK, KIND_PEER};

/// Default route metric for a network router when the declaration omits one.
fn default_metric() -> u16 {
    9999
}

fn default_true() -> bool {
    true
}

/// A NetBird network: a named container for remote resources and the routers
/// that advertise them.
///
/// Networks replace the older routes API. Each network owns a set of address
/// resources (hosts, subnets, or domains) and one or more routers (a peer or a
/// set of peer groups) that provide access to them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Network {
    pub name: String,

    #[serde(default)]
    pub description: String,

    /// Address resources exposed by this network.
    #[serde(default)]
    pub resources: Vec<NetworkResource>,

    /// Routers that advertise this network's resources.
    #[serde(default)]
    pub routers: Vec<NetworkRouter>,

    /// Path to the YAML file this network was loaded from.
    /// Set by the config loader; not serialized.
    #[serde(skip)]
    pub source_file: Option<String>,
}

/// A remote address exposed by a network, reachable by the listed groups.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkResource {
    pub name: String,

    #[serde(default)]
    pub description: String,

    /// A host (`1.1.1.1`), a subnet (`192.168.1.0/24`), or a domain
    /// (`example.com`, `*.example.com`).
    pub address: String,

    #[serde(default = "default_true")]
    pub enabled: bool,

    /// Declared group names that may reach this resource.
    #[serde(default)]
    pub groups: Vec<String>,
}

/// A router that advertises a network. Exactly one of `peer` or `peer_groups`
/// must be set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkRouter {
    /// Name of a single routing peer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peer: Option<String>,

    /// Names of peer groups used for high availability.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub peer_groups: Vec<String>,

    /// Route metric, 1 (highest priority) to 9999 (lowest).
    #[serde(default = "default_metric")]
    pub metric: u16,

    #[serde(default = "default_true")]
    pub masquerade: bool,

    #[serde(default = "default_true")]
    pub enabled: bool,
}

/// Canonical, comparable form of a network.
///
/// The API normalizes ids, group objects, and list ordering, so declared and
/// live state are compared through this common denominator.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkSpec {
    pub description: String,
    /// Sorted by resource name.
    pub resources: Vec<NetworkResourceSpec>,
    /// Sorted by router identity.
    pub routers: Vec<NetworkRouterSpec>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkResourceSpec {
    pub name: String,
    pub description: String,
    pub address: String,
    pub enabled: bool,
    /// Sorted group names.
    pub groups: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkRouterSpec {
    pub peer: Option<String>,
    /// Sorted group names.
    pub peer_groups: Vec<String>,
    pub metric: u16,
    pub masquerade: bool,
    pub enabled: bool,
}

impl NetworkRouterSpec {
    /// Stable identity of a router: the peer, or the sorted peer-group set.
    /// Routers have no name in the NetBird API, so this is how declared and
    /// live routers are matched.
    pub fn identity(&self) -> String {
        match (&self.peer, self.peer_groups.is_empty()) {
            (Some(peer), true) => format!("peer:{peer}"),
            (None, false) => format!("groups:{}", self.peer_groups.join(",")),
            _ => "invalid".to_string(),
        }
    }
}

/// Canonicalize a declared network into its comparable spec.
pub fn declared_network_spec(network: &Network) -> NetworkSpec {
    let mut resources: Vec<NetworkResourceSpec> = network
        .resources
        .iter()
        .map(|r| NetworkResourceSpec {
            name: r.name.clone(),
            description: r.description.clone(),
            address: r.address.clone(),
            enabled: r.enabled,
            groups: sorted(&r.groups),
        })
        .collect();
    resources.sort_by(|a, b| a.name.cmp(&b.name));

    let mut routers: Vec<NetworkRouterSpec> = network
        .routers
        .iter()
        .map(|r| NetworkRouterSpec {
            peer: r.peer.clone(),
            peer_groups: sorted(&r.peer_groups),
            metric: r.metric,
            masquerade: r.masquerade,
            enabled: r.enabled,
        })
        .collect();
    routers.sort_by_key(|router| router.identity());

    NetworkSpec {
        description: network.description.clone(),
        resources,
        routers,
    }
}

fn sorted(names: &[String]) -> Vec<String> {
    let mut sorted = names.to_vec();
    sorted.sort();
    sorted
}

impl Network {
    fn violation(&self, details: impl Into<String>) -> ResourceError {
        ResourceError::SchemaViolation {
            resource: KIND_NETWORK.to_string(),
            resource_name: self.name.clone(),
            details: details.into(),
        }
    }

    fn validate_resource(&self, resource: &NetworkResource) -> Result<(), ResourceError> {
        validate_name("network resource", &resource.name)?;

        if !is_valid_address(&resource.address) {
            return Err(self.violation(format!(
                "resource '{}': address '{}' is not a valid host, CIDR subnet, or domain",
                resource.name, resource.address
            )));
        }

        if resource.groups.is_empty() {
            return Err(self.violation(format!(
                "resource '{}': at least one group is required",
                resource.name
            )));
        }
        let mut seen = HashSet::new();
        for group in &resource.groups {
            validate_name(KIND_GROUP, group)?;
            if !seen.insert(group) {
                return Err(ResourceError::DuplicateName {
                    resource: format!("network '{}' resource group reference", self.name),
                    name: group.clone(),
                });
            }
        }
        Ok(())
    }

    fn validate_router(&self, router: &NetworkRouter) -> Result<(), ResourceError> {
        match (&router.peer, router.peer_groups.is_empty()) {
            (Some(_), true) => {
                validate_name(KIND_PEER, router.peer.as_deref().unwrap_or_default())?;
            }
            (None, false) => {
                let mut seen = HashSet::new();
                for group in &router.peer_groups {
                    validate_name(KIND_GROUP, group)?;
                    if !seen.insert(group) {
                        return Err(ResourceError::DuplicateName {
                            resource: format!(
                                "network '{}' router peer group reference",
                                self.name
                            ),
                            name: group.clone(),
                        });
                    }
                }
            }
            _ => {
                return Err(
                    self.violation("each router must set exactly one of 'peer' or 'peer_groups'")
                );
            }
        }

        if router.metric == 0 || router.metric > 9999 {
            return Err(self.violation(format!(
                "router metric {} is out of range; expected 1-9999",
                router.metric
            )));
        }
        Ok(())
    }
}

impl Resource for Network {
    fn name(&self) -> &str {
        &self.name
    }

    fn validate(&self) -> Result<(), ResourceError> {
        validate_name(KIND_NETWORK, &self.name)?;

        let mut resource_names = HashSet::new();
        for resource in &self.resources {
            if !resource_names.insert(resource.name.clone()) {
                return Err(ResourceError::DuplicateName {
                    resource: format!("network '{}' resource", self.name),
                    name: resource.name.clone(),
                });
            }
            self.validate_resource(resource)?;
        }

        let mut router_ids = HashSet::new();
        for router in &self.routers {
            self.validate_router(router)?;
            let identity = NetworkRouterSpec {
                peer: router.peer.clone(),
                peer_groups: sorted(&router.peer_groups),
                metric: router.metric,
                masquerade: router.masquerade,
                enabled: router.enabled,
            }
            .identity();
            if !router_ids.insert(identity.clone()) {
                return Err(ResourceError::DuplicateName {
                    resource: format!("network '{}' router", self.name),
                    name: identity,
                });
            }
        }

        Ok(())
    }
}

/// Validate the address forms NetBird accepts: a bare IP, CIDR, or domain.
///
/// Domains are intentionally permissive (NetBird accepts wildcards and
/// internationalized names); we only reject empty values and whitespace.
fn is_valid_address(value: &str) -> bool {
    let value = value.trim();
    if value.is_empty() || value.chars().any(char::is_whitespace) {
        return false;
    }
    if value.parse::<IpAddr>().is_ok() {
        return true;
    }
    if let Some((address, prefix)) = value.split_once('/') {
        let Ok(address) = address.parse::<IpAddr>() else {
            return false;
        };
        let Ok(prefix) = prefix.parse::<u8>() else {
            return false;
        };
        return match address {
            IpAddr::V4(_) => prefix <= 32,
            IpAddr::V6(_) => prefix <= 128,
        };
    }
    // Treat anything else as a domain name.
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn network() -> Network {
        Network {
            name: "office".to_string(),
            description: "Office LAN".to_string(),
            resources: vec![NetworkResource {
                name: "nas".to_string(),
                description: String::new(),
                address: "192.168.1.10".to_string(),
                enabled: true,
                groups: vec!["prod-servers".to_string()],
            }],
            routers: vec![NetworkRouter {
                peer: Some("gateway".to_string()),
                peer_groups: vec![],
                metric: 100,
                masquerade: true,
                enabled: true,
            }],
            source_file: None,
        }
    }

    #[test]
    fn valid_network_passes() {
        network().validate().unwrap();
    }

    #[test]
    fn address_forms() {
        assert!(is_valid_address("1.1.1.1"));
        assert!(is_valid_address("10.0.0.0/8"));
        assert!(is_valid_address("2001:db8::/32"));
        assert!(is_valid_address("example.com"));
        assert!(is_valid_address("*.example.com"));
        assert!(!is_valid_address(""));
        assert!(!is_valid_address("10.0.0.0/33"));
        assert!(!is_valid_address("not a host"));
    }

    #[test]
    fn router_requires_peer_xor_peer_groups() {
        let mut net = network();
        net.routers[0].peer_groups = vec!["routers".to_string()];
        assert!(net.validate().is_err());

        net.routers[0].peer = None;
        net.validate().unwrap();
    }

    #[test]
    fn duplicate_router_identity_is_rejected() {
        let mut net = network();
        net.routers.push(net.routers[0].clone());
        assert!(net.validate().is_err());
    }

    #[test]
    fn canonicalization_sorts_lists() {
        let mut a = network();
        a.resources[0].groups = vec!["b".into(), "a".into()];
        let mut b = a.clone();
        b.resources[0].groups.reverse();
        assert_eq!(declared_network_spec(&a), declared_network_spec(&b));
    }
}
