use netstate::resources::errors::ResourceError;
use netstate::resources::policy::{
    canonical_ports, declared_policy_spec, Policy, PolicyAction, PolicyProtocol, PortRange, Rule,
};
use netstate::resources::Resource;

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
        source_posture_checks: vec![],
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
