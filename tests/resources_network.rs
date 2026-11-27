use netstate::resources::network::{
    declared_network_spec, Network, NetworkResource, NetworkRouter,
};
use netstate::resources::Resource;

fn network() -> Network {
    Network {
        name: "office".to_string(),
        description: "Office LAN".to_string(),
        resources: vec![NetworkResource {
            name: "lan".to_string(),
            description: String::new(),
            address: "192.168.1.0/24".to_string(),
            enabled: true,
            groups: vec!["prod".to_string()],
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
fn yaml_defaults_are_applied() {
    let network: Network = serde_yaml::from_str(
        r#"
name: office
resources:
  - name: lan
    address: 192.168.1.0/24
    groups: [prod]
routers:
  - peer: gateway
"#,
    )
    .unwrap();

    assert_eq!(network.description, "");
    assert!(network.resources[0].enabled);
    assert!(network.routers[0].masquerade);
    assert!(network.routers[0].enabled);
    assert_eq!(network.routers[0].metric, 9999);
}

#[test]
fn valid_network_passes() {
    network().validate().unwrap();
}

#[test]
fn resource_requires_a_group() {
    let mut net = network();
    net.resources[0].groups.clear();
    let err = net.validate().unwrap_err().to_string();
    assert!(err.contains("at least one group"), "{err}");
}

#[test]
fn invalid_subnet_is_rejected() {
    let mut net = network();
    net.resources[0].address = "192.168.1.0/33".to_string();
    let err = net.validate().unwrap_err().to_string();
    assert!(err.contains("not a valid host"), "{err}");
}

#[test]
fn router_requires_peer_xor_peer_groups() {
    let mut net = network();
    net.routers[0].peer_groups = vec!["routers".to_string()];
    let err = net.validate().unwrap_err().to_string();
    assert!(err.contains("exactly one"), "{err}");

    net.routers[0].peer = None;
    net.validate().unwrap();
}

#[test]
fn router_metric_must_be_in_range() {
    let mut net = network();
    net.routers[0].metric = 0;
    let err = net.validate().unwrap_err().to_string();
    assert!(err.contains("1-9999"), "{err}");

    net.routers[0].metric = 10000;
    assert!(net.validate().is_err());
}

#[test]
fn duplicate_resource_and_router_identities_are_rejected() {
    let mut net = network();
    net.resources.push(net.resources[0].clone());
    assert!(net.validate().is_err());

    let mut net = network();
    net.routers.push(net.routers[0].clone());
    assert!(net.validate().is_err());
}

#[test]
fn canonicalization_sorts_groups_and_routers() {
    let mut a = network();
    a.resources[0].groups = vec!["b".into(), "a".into()];
    a.routers.push(NetworkRouter {
        peer: None,
        peer_groups: vec!["r2".into(), "r1".into()],
        metric: 200,
        masquerade: false,
        enabled: true,
    });
    let mut b = a.clone();
    b.resources[0].groups.reverse();
    b.routers[1].peer_groups.reverse();
    assert_eq!(declared_network_spec(&a), declared_network_spec(&b));
}
