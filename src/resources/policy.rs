use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::resources::errors::ResourceError;
use crate::resources::names::validate_name;
use crate::resources::{Resource, KIND_GROUP, KIND_POLICY};

/// NetBird policy traffic action.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PolicyAction {
    Accept,
    Drop,
}

/// NetBird policy rule traffic types.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PolicyProtocol {
    All,
    Tcp,
    Udp,
    Icmp,
    #[serde(rename = "netbird-ssh")]
    NetbirdSsh,
}

impl PolicyProtocol {
    /// Whether this protocol uses ports at all. `all`, `icmp`, and
    /// `netbird-ssh` never carry a port specification.
    pub fn uses_ports(self) -> bool {
        matches!(self, PolicyProtocol::Tcp | PolicyProtocol::Udp)
    }
}

/// A port range, `start..=end` inclusive.
///
/// A single port is expressed as a range with equal start and end (the same
/// convention NetBird uses, e.g. `{"start": 443, "end": 443}`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PortRange {
    pub start: u16,
    pub end: u16,
}

/// A single rule inside a declared policy.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Rule {
    pub name: String,

    #[serde(default)]
    pub description: String,

    #[serde(default = "default_true")]
    pub enabled: bool,

    /// `accept` or `drop`.
    pub action: PolicyAction,

    #[serde(default)]
    pub bidirectional: bool,

    /// Defaults to `all`, which never takes ports.
    #[serde(default = "default_protocol")]
    pub protocol: PolicyProtocol,

    /// Port specifications as strings, e.g. `["443", "8000-8999"]`.
    /// Mutually exclusive with `port_ranges`.
    #[serde(default)]
    pub ports: Vec<String>,

    /// Port ranges, e.g. `[{start: 8000, end: 8999}]`.
    /// Mutually exclusive with `ports`.
    #[serde(default)]
    pub port_ranges: Vec<PortRange>,

    /// Declared source group names.
    #[serde(default)]
    pub sources: Vec<String>,

    /// Declared destination group names.
    #[serde(default)]
    pub destinations: Vec<String>,
}

/// A declared policy.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Policy {
    pub name: String,

    #[serde(default)]
    pub description: String,

    #[serde(default = "default_true")]
    pub enabled: bool,

    /// Policies without rules are meaningless; NetBird requires at least one.
    #[serde(default)]
    pub rules: Vec<Rule>,

    /// Path to the YAML file this policy was loaded from.
    /// Set by the config loader; not serialized.
    #[serde(skip)]
    pub source_file: Option<String>,
}

/// Canonical, comparable form of a rule.
///
/// The declared and live representations drift apart in harmless ways the
/// NetBird API normalizes (single ports become start==end ranges, group
/// objects vs ids, list ordering). `RuleSpec`/`PolicySpec` are the common
/// denominator used for drift detection and hashing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleSpec {
    pub name: String,
    pub enabled: bool,
    pub action: PolicyAction,
    pub protocol: PolicyProtocol,
    /// Normalized, sorted port ranges (empty when the protocol has no ports).
    pub ports: Vec<PortRange>,
    pub bidirectional: bool,
    /// Sorted source group names.
    pub sources: Vec<String>,
    /// Sorted destination group names.
    pub destinations: Vec<String>,
}

/// Canonical, comparable form of a policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PolicySpec {
    pub enabled: bool,
    /// Rule order is preserved: for `drop` rules NetBird applies rules in
    /// order, so reordering is real drift even when the set is unchanged.
    pub rules: Vec<RuleSpec>,
}

/// Canonicalize a declared policy into its comparable spec.
///
/// Field-level validation must have run already (via the `Resource` trait),
/// so port strings parse without error; unparseable entries are dropped
/// defensively and logged.
pub fn declared_policy_spec(policy: &Policy) -> PolicySpec {
    PolicySpec {
        enabled: policy.enabled,
        rules: policy
            .rules
            .iter()
            .map(|r| RuleSpec {
                name: r.name.clone(),
                enabled: r.enabled,
                action: r.action,
                protocol: r.protocol,
                ports: canonical_ports(&r.ports, &r.port_ranges),
                bidirectional: r.bidirectional,
                sources: sorted(&r.sources),
                destinations: sorted(&r.destinations),
            })
            .collect(),
    }
}

/// Normalize declared port strings plus explicit ranges into one sorted,
/// de-duplicated range list.
pub fn canonical_ports(ports: &[String], ranges: &[PortRange]) -> Vec<PortRange> {
    let mut out: Vec<PortRange> = ranges.to_vec();
    for spec in ports {
        if let Some((start, end)) = parse_port_spec(spec) {
            out.push(PortRange { start, end });
        } else {
            tracing::debug!(port = %spec, "ignoring unparseable port spec");
        }
    }
    out.sort_by_key(|p| (p.start, p.end));
    out.dedup();
    out
}

/// Parse a port spec of the form `"443"` or `"8000-8999"`.
fn parse_port_spec(spec: &str) -> Option<(u16, u16)> {
    let (start, end) = match spec.split_once('-') {
        Some((s, e)) => (s, e),
        None => (spec, spec),
    };
    let start: u16 = start.trim().parse().ok()?;
    let end: u16 = end.trim().parse().ok()?;
    if start == 0 || end == 0 || start > end {
        return None;
    }
    Some((start, end))
}

fn sorted(names: &[String]) -> Vec<String> {
    let mut sorted = names.to_vec();
    sorted.sort();
    sorted
}

fn default_true() -> bool {
    true
}

fn default_protocol() -> PolicyProtocol {
    PolicyProtocol::All
}

impl Policy {
    fn validate_rule(&self, rule: &Rule) -> Result<(), ResourceError> {
        let ctx = |details: String| ResourceError::SchemaViolation {
            resource: KIND_POLICY.to_string(),
            resource_name: self.name.clone(),
            details,
        };

        validate_name("rule", &rule.name)?;

        if !rule.ports.is_empty() && !rule.port_ranges.is_empty() {
            return Err(ctx(format!(
                "rule '{}': 'ports' and 'port_ranges' are mutually exclusive",
                rule.name
            )));
        }
        for spec in &rule.ports {
            if parse_port_spec(spec).is_none() {
                return Err(ctx(format!(
                    "rule '{}': port spec '{spec}' is not a valid port number or range \
                     (expected e.g. \"443\" or \"8000-8999\")",
                    rule.name
                )));
            }
        }
        for range in &rule.port_ranges {
            if range.start == 0 || range.start > range.end {
                return Err(ctx(format!(
                    "rule '{}': invalid port range {}-{}",
                    rule.name, range.start, range.end
                )));
            }
        }
        if !rule.protocol.uses_ports() && (!rule.ports.is_empty() || !rule.port_ranges.is_empty()) {
            return Err(ctx(format!(
                "rule '{}': protocol '{}' does not accept ports",
                rule.name,
                format_protocol(rule.protocol)
            )));
        }
        if rule.sources.is_empty() {
            return Err(ctx(format!(
                "rule '{}': at least one source group is required",
                rule.name
            )));
        }
        if rule.destinations.is_empty() {
            return Err(ctx(format!(
                "rule '{}': at least one destination group is required",
                rule.name
            )));
        }
        let mut seen = HashSet::new();
        for group in rule.sources.iter() {
            validate_name(KIND_GROUP, group)?;
            if !seen.insert(group) {
                return Err(ResourceError::DuplicateName {
                    resource: format!("rule '{}' source group reference", rule.name),
                    name: group.clone(),
                });
            }
        }
        let mut seen = HashSet::new();
        for group in rule.destinations.iter() {
            validate_name(KIND_GROUP, group)?;
            if !seen.insert(group) {
                return Err(ResourceError::DuplicateName {
                    resource: format!("rule '{}' destination group reference", rule.name),
                    name: group.clone(),
                });
            }
        }
        Ok(())
    }
}

fn format_protocol(p: PolicyProtocol) -> &'static str {
    match p {
        PolicyProtocol::All => "all",
        PolicyProtocol::Tcp => "tcp",
        PolicyProtocol::Udp => "udp",
        PolicyProtocol::Icmp => "icmp",
        PolicyProtocol::NetbirdSsh => "netbird-ssh",
    }
}

impl Resource for Policy {
    fn name(&self) -> &str {
        &self.name
    }

    fn validate(&self) -> Result<(), ResourceError> {
        validate_name(KIND_POLICY, &self.name)?;

        if self.rules.is_empty() {
            return Err(ResourceError::MissingField {
                resource: KIND_POLICY.to_string(),
                resource_name: self.name.clone(),
                field: "rules".to_string(),
            });
        }
        if self.rules.len() > 1 {
            return Err(ResourceError::SchemaViolation {
                resource: KIND_POLICY.to_string(),
                resource_name: self.name.clone(),
                details: format!(
                    "declares {} rules, but NetBird's API only applies the first rule of a \
                     policy (upstream issue netbirdio/netbird#3583). Declare exactly one rule \
                     per policy until the API supports more",
                    self.rules.len()
                ),
            });
        }

        let mut names = HashSet::new();
        for rule in &self.rules {
            self.validate_rule(rule)?;
            if !names.insert(rule.name.clone()) {
                return Err(ResourceError::DuplicateName {
                    resource: "policy rule".to_string(),
                    name: rule.name.clone(),
                });
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rule(name: &str) -> Rule {
        Rule {
            name: name.to_string(),
            description: String::new(),
            enabled: true,
            action: PolicyAction::Accept,
            bidirectional: false,
            protocol: PolicyProtocol::Tcp,
            ports: vec!["443".into()],
            port_ranges: vec![],
            sources: vec!["admins".into()],
            destinations: vec!["prod".into()],
        }
    }

    fn policy(name: &str, rules: Vec<Rule>) -> Policy {
        Policy {
            name: name.to_string(),
            description: String::new(),
            enabled: true,
            rules,
            source_file: None,
        }
    }

    #[test]
    fn same_group_in_sources_and_destinations_is_ok() {
        let mut r = rule("loop");
        r.destinations = vec!["admins".into()];
        assert!(policy("p", vec![r]).validate().is_ok());
    }

    #[test]
    fn duplicate_group_within_a_list_is_rejected() {
        let mut r = rule("dup");
        r.sources = vec!["admins".into(), "admins".into()];
        let err = policy("p", vec![r]).validate().unwrap_err();
        assert!(matches!(err, ResourceError::DuplicateName { .. }));
    }

    #[test]
    fn valid_policy_validates() {
        assert!(policy("allow-ssh", vec![rule("ssh")]).validate().is_ok());
    }

    #[test]
    fn empty_rules_are_rejected() {
        let err = policy("no-rules", vec![]).validate().unwrap_err();
        assert!(matches!(err, ResourceError::MissingField { .. }));
    }

    #[test]
    fn multiple_rules_are_rejected() {
        let err = policy("multi", vec![rule("ssh"), rule("web")])
            .validate()
            .unwrap_err();
        assert!(matches!(
            err,
            ResourceError::SchemaViolation { ref details, .. }
                if details.contains("#3583")
        ));
    }

    #[test]
    fn ports_and_ranges_are_mutually_exclusive() {
        let mut r = rule("x");
        r.port_ranges = vec![PortRange { start: 80, end: 80 }];
        let err = policy("p", vec![r]).validate().unwrap_err();
        assert!(matches!(
            err,
            ResourceError::SchemaViolation { ref details, .. }
                if details.contains("mutually exclusive")
        ));
    }

    #[test]
    fn invalid_port_spec_is_rejected() {
        let mut r = rule("x");
        r.ports = vec!["not-a-port".into()];
        let err = policy("p", vec![r]).validate().unwrap_err();
        assert!(matches!(err, ResourceError::SchemaViolation { .. }));
    }

    #[test]
    fn reversed_port_range_is_rejected() {
        let mut r = rule("x");
        r.ports = vec![];
        r.port_ranges = vec![PortRange {
            start: 9000,
            end: 80,
        }];
        let err = policy("p", vec![r]).validate().unwrap_err();
        assert!(matches!(err, ResourceError::SchemaViolation { .. }));
    }

    #[test]
    fn ports_on_portless_protocol_are_rejected() {
        let mut r = rule("x");
        r.protocol = PolicyProtocol::Icmp;
        let err = policy("p", vec![r]).validate().unwrap_err();
        assert!(matches!(err, ResourceError::SchemaViolation { .. }));
    }

    #[test]
    fn empty_sources_are_rejected() {
        let mut r = rule("x");
        r.sources = vec![];
        let err = policy("p", vec![r]).validate().unwrap_err();
        assert!(matches!(err, ResourceError::SchemaViolation { .. }));
    }

    #[test]
    fn ports_ok_for_tcp_udp_only() {
        let tcp = rule("tcp");
        assert!(policy("t", vec![tcp]).validate().is_ok());

        let mut udp = rule("udp");
        udp.protocol = PolicyProtocol::Udp;
        assert!(policy("u", vec![udp]).validate().is_ok());

        let mut all = rule("all");
        all.protocol = PolicyProtocol::All;
        all.ports = vec![];
        assert!(policy("a", vec![all]).validate().is_ok());

        let mut ssh = rule("ssh");
        ssh.protocol = PolicyProtocol::NetbirdSsh;
        ssh.ports = vec![];
        assert!(policy("s", vec![ssh]).validate().is_ok());
    }

    #[test]
    fn canonical_ports_unifies_and_sorts() {
        let ports = canonical_ports(
            &["8000-8005".into(), "22".into(), "22".into()],
            &[PortRange {
                start: 443,
                end: 443,
            }],
        );
        assert_eq!(
            ports,
            vec![
                PortRange { start: 22, end: 22 },
                PortRange {
                    start: 443,
                    end: 443
                },
                PortRange {
                    start: 8000,
                    end: 8005
                },
            ]
        );
    }

    #[test]
    fn canonical_ports_drops_garbage() {
        let ports = canonical_ports(&["bogus".into()], &[]);
        assert!(ports.is_empty());
    }

    #[test]
    fn spec_is_normalized_and_order_sensitive() {
        let mut a = policy("p", vec![rule("web")]);
        let mut b = policy("p", vec![rule("web")]);
        assert_eq!(declared_policy_spec(&a), declared_policy_spec(&b));

        b.rules[0].ports = vec!["8443".into()];
        assert_ne!(declared_policy_spec(&a), declared_policy_spec(&b));

        b.rules[0].ports = vec!["443".into()];
        b.rules[0].sources = vec!["devs".into(), "admins".into()];
        a.rules[0].sources = vec!["admins".into(), "devs".into()];
        // order-insensitive grouping
        assert_eq!(declared_policy_spec(&a), declared_policy_spec(&b));
    }

    #[test]
    fn policy_deserializes_with_defaults() {
        let yaml = "name: allow\nenabled: true\nrules:\n  - name: r\n    action: accept\n    protocol: tcp\n    ports: [\"443\"]\n    sources: [admins]\n    destinations: [prod]\n";
        let p: Policy = serde_yaml::from_str(yaml).unwrap();
        assert_eq!(p.name, "allow");
        assert_eq!(p.rules.len(), 1);
        assert!(!p.rules[0].bidirectional);
        assert_eq!(p.rules[0].protocol, PolicyProtocol::Tcp);
        assert!(p.description.is_empty());
    }
}
