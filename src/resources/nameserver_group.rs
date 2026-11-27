use std::collections::HashSet;
use std::net::IpAddr;

use serde::{Deserialize, Serialize};

use crate::resources::errors::ResourceError;
use crate::resources::names::validate_name;
use crate::resources::{Resource, KIND_GROUP, KIND_NAMESERVER_GROUP};

/// NetBird only supports UDP nameservers today.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum NameserverType {
    #[default]
    Udp,
}

fn default_port() -> u16 {
    53
}

fn default_true() -> bool {
    true
}

/// One DNS server inside a nameserver group.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Nameserver {
    /// IP address of the resolver.
    pub ip: String,

    #[serde(default)]
    pub ns_type: NameserverType,

    #[serde(default = "default_port")]
    pub port: u16,
}

/// A NetBird DNS nameserver group.
///
/// A group routes DNS for the peers in the listed groups. It is either
/// **primary** (resolves all domains and has no `domains`) or a **match-domain**
/// group (non-empty `domains`, `primary: false`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NameserverGroup {
    /// Group name, 1-40 characters (NetBird's limit).
    pub name: String,

    #[serde(default)]
    pub description: String,

    /// One to three resolvers.
    pub nameservers: Vec<Nameserver>,

    #[serde(default = "default_true")]
    pub enabled: bool,

    /// Declared group names whose peers use this nameserver group.
    #[serde(default)]
    pub groups: Vec<String>,

    /// Primary groups resolve all domains and must have no `domains`.
    #[serde(default)]
    pub primary: bool,

    /// Match domains for a non-primary group. Must be non-empty when
    /// `primary` is false.
    #[serde(default)]
    pub domains: Vec<String>,

    /// Whether match domains are used as search domains. Only valid for a
    /// non-primary group.
    #[serde(default)]
    pub search_domains_enabled: bool,

    /// Path to the YAML file this group was loaded from.
    /// Set by the config loader; not serialized.
    #[serde(skip)]
    pub source_file: Option<String>,
}

/// Canonical, comparable form of a nameserver group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NameserverGroupSpec {
    pub description: String,
    /// Sorted by IP, port, and type.
    pub nameservers: Vec<NameserverSpec>,
    pub enabled: bool,
    /// Sorted group names.
    pub groups: Vec<String>,
    pub primary: bool,
    /// Sorted match domains.
    pub domains: Vec<String>,
    pub search_domains_enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NameserverSpec {
    pub ip: String,
    pub ns_type: NameserverType,
    pub port: u16,
}

pub fn declared_nameserver_group_spec(group: &NameserverGroup) -> NameserverGroupSpec {
    nameserver_group_spec(
        &group.description,
        &group.nameservers,
        group.enabled,
        &group.groups,
        group.primary,
        &group.domains,
        group.search_domains_enabled,
    )
}

/// Build the canonical spec from raw parts; used by both declared and live
/// state so ordering never causes false drift.
pub fn nameserver_group_spec(
    description: &str,
    nameservers: &[Nameserver],
    enabled: bool,
    groups: &[String],
    primary: bool,
    domains: &[String],
    search_domains_enabled: bool,
) -> NameserverGroupSpec {
    let mut nameservers: Vec<NameserverSpec> = nameservers
        .iter()
        .map(|ns| NameserverSpec {
            ip: ns.ip.clone(),
            ns_type: ns.ns_type,
            port: ns.port,
        })
        .collect();
    nameservers.sort_by(|a, b| {
        (&a.ip, a.port, format!("{:?}", a.ns_type)).cmp(&(
            &b.ip,
            b.port,
            format!("{:?}", b.ns_type),
        ))
    });

    NameserverGroupSpec {
        description: description.to_string(),
        nameservers,
        enabled,
        groups: sorted(groups),
        primary,
        domains: sorted(domains),
        search_domains_enabled,
    }
}

fn sorted(values: &[String]) -> Vec<String> {
    let mut sorted = values.to_vec();
    sorted.sort();
    sorted
}

impl NameserverGroup {
    fn violation(&self, details: impl Into<String>) -> ResourceError {
        ResourceError::SchemaViolation {
            resource: KIND_NAMESERVER_GROUP.to_string(),
            resource_name: self.name.clone(),
            details: details.into(),
        }
    }
}

impl Resource for NameserverGroup {
    fn name(&self) -> &str {
        &self.name
    }

    fn validate(&self) -> Result<(), ResourceError> {
        validate_name(KIND_NAMESERVER_GROUP, &self.name)?;
        if self.name.chars().count() > 40 {
            return Err(self.violation("name must be at most 40 characters"));
        }

        if self.nameservers.is_empty() || self.nameservers.len() > 3 {
            return Err(self.violation("nameservers must contain 1 to 3 entries"));
        }

        let mut seen_nameservers = HashSet::new();
        for nameserver in &self.nameservers {
            if nameserver.ip.parse::<IpAddr>().is_err() {
                return Err(self.violation(format!(
                    "nameserver '{}' is not a valid IP address",
                    nameserver.ip
                )));
            }
            if nameserver.port == 0 {
                return Err(self.violation("nameserver port must be between 1 and 65535"));
            }
            let key = NameserverSpec {
                ip: nameserver.ip.clone(),
                ns_type: nameserver.ns_type,
                port: nameserver.port,
            };
            if !seen_nameservers.insert(key) {
                return Err(ResourceError::DuplicateName {
                    resource: format!("nameserver group '{}' nameserver", self.name),
                    name: nameserver.ip.clone(),
                });
            }
        }

        if self.groups.is_empty() {
            return Err(self.violation("at least one distribution group is required"));
        }
        let mut seen_groups = HashSet::new();
        for group in &self.groups {
            validate_name(KIND_GROUP, group)?;
            if !seen_groups.insert(group) {
                return Err(ResourceError::DuplicateName {
                    resource: format!("nameserver group '{}' distribution group", self.name),
                    name: group.clone(),
                });
            }
        }

        if self.primary {
            if !self.domains.is_empty() {
                return Err(self.violation(
                    "a primary nameserver group must not declare domains; set primary: false to use match domains",
                ));
            }
            if self.search_domains_enabled {
                return Err(
                    self.violation("search_domains_enabled requires a non-empty domains list")
                );
            }
        } else if self.domains.is_empty() {
            return Err(self.violation(
                "a non-primary nameserver group must declare at least one domain (or set primary: true)",
            ));
        }

        let mut seen_domains = HashSet::new();
        for domain in &self.domains {
            let domain = domain.trim();
            if domain.is_empty() || domain.chars().any(char::is_whitespace) {
                return Err(self.violation("domains must be non-empty and contain no whitespace"));
            }
            if !seen_domains.insert(domain) {
                return Err(ResourceError::DuplicateName {
                    resource: format!("nameserver group '{}' domain", self.name),
                    name: domain.to_string(),
                });
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group() -> NameserverGroup {
        NameserverGroup {
            name: "google".to_string(),
            description: "Google DNS".to_string(),
            nameservers: vec![Nameserver {
                ip: "8.8.8.8".to_string(),
                ns_type: NameserverType::Udp,
                port: 53,
            }],
            enabled: true,
            groups: vec!["prod".to_string()],
            primary: true,
            domains: vec![],
            search_domains_enabled: false,
            source_file: None,
        }
    }

    #[test]
    fn valid_primary_group() {
        group().validate().unwrap();
    }

    #[test]
    fn yaml_defaults_are_applied() {
        let group: NameserverGroup = serde_yaml::from_str(
            r#"
name: google
nameservers:
  - ip: 8.8.8.8
groups: [prod]
primary: true
"#,
        )
        .unwrap();
        assert!(group.enabled);
        assert_eq!(group.nameservers[0].port, 53);
        assert_eq!(group.nameservers[0].ns_type, NameserverType::Udp);
        assert!(group.description.is_empty());
    }

    #[test]
    fn primary_and_domains_are_mutually_exclusive() {
        let mut group = group();
        group.domains = vec!["example.com".to_string()];
        assert!(group.validate().is_err());

        group.primary = false;
        group.validate().unwrap();

        group.domains.clear();
        assert!(group.validate().is_err());
    }

    #[test]
    fn search_domains_require_domains() {
        let mut group = group();
        group.search_domains_enabled = true;
        assert!(group.validate().is_err());
    }

    #[test]
    fn nameserver_count_and_ip_are_validated() {
        let mut group = group();
        group.nameservers.clear();
        assert!(group.validate().is_err());

        group.nameservers = vec![Nameserver {
            ip: "not-an-ip".to_string(),
            ns_type: NameserverType::Udp,
            port: 53,
        }];
        assert!(group.validate().is_err());
    }

    #[test]
    fn name_length_is_capped() {
        let mut group = group();
        group.name = "x".repeat(41);
        assert!(group.validate().is_err());
    }

    #[test]
    fn canonicalization_sorts_lists() {
        let mut a = group();
        a.primary = false;
        a.domains = vec!["b.example".into(), "a.example".into()];
        a.groups = vec!["b".into(), "a".into()];
        a.nameservers = vec![
            Nameserver {
                ip: "1.1.1.1".into(),
                ns_type: NameserverType::Udp,
                port: 53,
            },
            Nameserver {
                ip: "8.8.8.8".into(),
                ns_type: NameserverType::Udp,
                port: 53,
            },
        ];
        let mut b = a.clone();
        b.domains.reverse();
        b.groups.reverse();
        b.nameservers.reverse();
        assert_eq!(
            declared_nameserver_group_spec(&a),
            declared_nameserver_group_spec(&b)
        );
    }
}
