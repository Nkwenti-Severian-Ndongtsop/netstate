use netstate::config::server::ServerConfig;
use netstate::engine::dependency::validate_declarations;
use netstate::errors::NetstateError;
use netstate::resources::errors::ResourceError;
use netstate::resources::group::Group;
use netstate::resources::peer::Peer;
use netstate::resources::policy::{Policy, PolicyAction, PolicyProtocol, Rule};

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

fn rule(name: &str, sources: &[&str], destinations: &[&str]) -> Rule {
    Rule {
        name: name.to_string(),
        description: String::new(),
        enabled: true,
        action: PolicyAction::Accept,
        bidirectional: false,
        protocol: PolicyProtocol::All,
        ports: vec![],
        port_ranges: vec![],
        sources: sources.iter().map(|s| s.to_string()).collect(),
        destinations: destinations.iter().map(|s| s.to_string()).collect(),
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
fn empty_config_validates() {
    let cfg = ServerConfig {
        groups: vec![],
        peers: vec![],
        policies: vec![],
        posture_checks: vec![],
        networks: vec![],
        nameserver_groups: vec![],
        dns_settings: None,
        setup_keys: vec![],
    };
    assert!(validate_declarations(&cfg).is_ok());
}

#[test]
fn resolved_membership_validates() {
    let cfg = ServerConfig {
        groups: vec![group("prod", &["web-01", "web-02"])],
        peers: vec![peer("web-01"), peer("web-02")],
        policies: vec![],
        posture_checks: vec![],
        networks: vec![],
        nameserver_groups: vec![],
        dns_settings: None,
        setup_keys: vec![],
    };
    assert!(validate_declarations(&cfg).is_ok());
}

#[test]
fn unresolved_peer_reference_fails() {
    let cfg = ServerConfig {
        groups: vec![group("prod", &["web-01"])],
        peers: vec![],
        policies: vec![],
        posture_checks: vec![],
        networks: vec![],
        nameserver_groups: vec![],
        dns_settings: None,
        setup_keys: vec![],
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
        posture_checks: vec![],
        networks: vec![],
        nameserver_groups: vec![],
        dns_settings: None,
        setup_keys: vec![],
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
        posture_checks: vec![],
        networks: vec![],
        nameserver_groups: vec![],
        dns_settings: None,
        setup_keys: vec![],
    };
    let err = validate_declarations(&cfg).unwrap_err();
    assert!(matches!(
        err,
        NetstateError::Resource(ResourceError::DuplicateName { .. })
    ));
}

#[test]
fn lenient_peer_reference_name_is_accepted() {
    // NetBird allows spaces in names, so a group member with a space is valid
    // at validation time (it must still resolve to a declared peer).
    let cfg = ServerConfig {
        groups: vec![group("prod", &["has space"])],
        peers: vec![peer("has space")],
        policies: vec![],
        posture_checks: vec![],
        networks: vec![],
        nameserver_groups: vec![],
        dns_settings: None,
        setup_keys: vec![],
    };
    assert!(validate_declarations(&cfg).is_ok());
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
        posture_checks: vec![],
        networks: vec![],
        nameserver_groups: vec![],
        dns_settings: None,
        setup_keys: vec![],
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
        posture_checks: vec![],
        networks: vec![],
        nameserver_groups: vec![],
        dns_settings: None,
        setup_keys: vec![],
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
