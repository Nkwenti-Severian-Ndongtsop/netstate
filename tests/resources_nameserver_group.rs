use netstate::resources::nameserver_group::{
    declared_nameserver_group_spec, Nameserver, NameserverGroup, NameserverType,
};
use netstate::resources::Resource;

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
    let err = group.validate().unwrap_err().to_string();
    assert!(err.contains("search_domains_enabled"), "{err}");
}

#[test]
fn nameserver_count_ip_and_port_are_validated() {
    let mut group = group();
    group.nameservers.clear();
    assert!(group.validate().is_err());

    group.nameservers = vec![Nameserver {
        ip: "not-an-ip".to_string(),
        ns_type: NameserverType::Udp,
        port: 53,
    }];
    assert!(group.validate().is_err());

    group.nameservers[0].ip = "1.1.1.1".to_string();
    group.nameservers[0].port = 0;
    assert!(group.validate().is_err());

    group.nameservers[0].port = 53;
    group.nameservers.extend([
        Nameserver {
            ip: "8.8.4.4".into(),
            ns_type: NameserverType::Udp,
            port: 53,
        },
        Nameserver {
            ip: "9.9.9.9".into(),
            ns_type: NameserverType::Udp,
            port: 53,
        },
        Nameserver {
            ip: "1.0.0.1".into(),
            ns_type: NameserverType::Udp,
            port: 53,
        },
    ]);
    assert!(group.validate().is_err());
}

#[test]
fn name_length_is_capped() {
    let mut group = group();
    group.name = "x".repeat(41);
    assert!(group.validate().is_err());
}

#[test]
fn duplicate_nameservers_and_groups_are_rejected() {
    let mut duplicate_nameservers = group();
    duplicate_nameservers
        .nameservers
        .push(duplicate_nameservers.nameservers[0].clone());
    assert!(duplicate_nameservers.validate().is_err());

    let mut duplicate_groups = group();
    duplicate_groups.groups.push("prod".to_string());
    assert!(duplicate_groups.validate().is_err());
}

#[test]
fn canonicalization_sorts_lists() {
    let mut a = group();
    a.primary = false;
    a.domains = vec!["b.example".into(), "a.example".into()];
    a.groups = vec!["b".into(), "a".into()];
    a.nameservers = vec![
        Nameserver {
            ip: "8.8.8.8".into(),
            ns_type: NameserverType::Udp,
            port: 53,
        },
        Nameserver {
            ip: "1.1.1.1".into(),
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
