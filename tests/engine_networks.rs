mod common;

use netstate::api::networks::{LiveNetwork, NetworkDto, NetworkResourceDto, NetworkRouterDto};
use netstate::api::policies::GroupRef;
use netstate::config::server::ServerConfig;
use netstate::config::tool::{ManualChangesConfig, ToolConfig};
use netstate::engine::apply::apply;
use netstate::engine::diff::{classify_networks, ResourceStatus};
use netstate::engine::kinds::KIND_NETWORK;
use netstate::engine::state::{Decision, Entry, Ledger};
use netstate::resources::group::Group;
use netstate::resources::network::{Network, NetworkResource, NetworkRouter};
use netstate::resources::peer::Peer;
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn network() -> Network {
    Network {
        name: "office".to_string(),
        description: "Office LAN".to_string(),
        resources: vec![NetworkResource {
            name: "lan".to_string(),
            description: "Office subnet".to_string(),
            address: "192.168.1.0/24".to_string(),
            enabled: true,
            groups: vec!["prod".to_string()],
        }],
        routers: vec![NetworkRouter {
            peer: Some("gw".to_string()),
            peer_groups: vec![],
            metric: 100,
            masquerade: true,
            enabled: true,
        }],
        source_file: None,
    }
}

fn group() -> Group {
    Group {
        name: "prod".to_string(),
        description: String::new(),
        peers: vec![],
        source_file: None,
    }
}

fn peer() -> Peer {
    Peer {
        name: "gw".to_string(),
        description: String::new(),
        source_file: None,
    }
}

fn dto_network(name: &str, description: &str) -> NetworkDto {
    NetworkDto {
        id: "n1".to_string(),
        name: name.to_string(),
        description: description.to_string(),
        routers: vec!["rt1".to_string()],
        resources: vec!["r1".to_string()],
        policies: vec![],
        routing_peers_count: 1,
    }
}

fn dto_resource(address: &str) -> NetworkResourceDto {
    NetworkResourceDto {
        id: "r1".to_string(),
        name: "lan".to_string(),
        description: "Office subnet".to_string(),
        address: address.to_string(),
        enabled: true,
        groups: vec![GroupRef {
            id: "g1".to_string(),
            name: "prod".to_string(),
        }],
    }
}

fn dto_router(metric: u16) -> NetworkRouterDto {
    NetworkRouterDto {
        id: "rt1".to_string(),
        peer: Some("p1".to_string()),
        peer_groups: vec![],
        metric,
        masquerade: true,
        enabled: true,
    }
}

fn live(description: &str, address: &str, metric: u16) -> LiveNetwork {
    LiveNetwork {
        network: dto_network("office", description),
        resources: vec![dto_resource(address)],
        routers: vec![dto_router(metric)],
    }
}

fn maps() -> (
    std::collections::HashMap<String, String>,
    std::collections::HashMap<String, String>,
) {
    let groups = [("g1".to_string(), "prod".to_string())]
        .into_iter()
        .collect();
    let peers = [("p1".to_string(), "gw".to_string())].into_iter().collect();
    (groups, peers)
}

fn server_config(networks: Vec<Network>) -> ServerConfig {
    ServerConfig {
        groups: vec![group()],
        peers: vec![peer()],
        policies: vec![],
        posture_checks: vec![],
        networks,
        nameserver_groups: vec![],
        dns_settings: None,
        setup_keys: vec![],
    }
}

fn tool(mode: &str) -> ToolConfig {
    ToolConfig {
        resources: vec![KIND_NETWORK.to_string()],
        manual_changes: ManualChangesConfig {
            mode: mode.to_string(),
        },
        ..ToolConfig::default()
    }
}

#[test]
fn classifies_network_states() {
    let (group_names, peer_names) = maps();

    let in_sync = classify_networks(
        &[network()],
        &[live("Office LAN", "192.168.1.0/24", 100)],
        &group_names,
        &peer_names,
        &Ledger::default(),
    );
    assert!(matches!(in_sync[0], ResourceStatus::InSync { kind, .. } if kind == KIND_NETWORK));

    let modified = classify_networks(
        &[network()],
        &[live("drifted", "10.0.0.0/8", 200)],
        &group_names,
        &peer_names,
        &Ledger::default(),
    );
    assert!(matches!(modified[0], ResourceStatus::ManualModified { .. }));

    let mut ledger = Ledger::default();
    ledger.resources.insert(
        Ledger::key(KIND_NETWORK, "office"),
        Entry {
            applied_hash: Some("old".to_string()),
            ..Entry::new()
        },
    );
    let deleted = classify_networks(&[network()], &[], &group_names, &peer_names, &ledger);
    assert!(matches!(deleted[0], ResourceStatus::ManualDeleted { .. }));

    let rogue = classify_networks(
        &[],
        &[live("Office LAN", "192.168.1.0/24", 100)],
        &group_names,
        &peer_names,
        &Ledger::default(),
    );
    assert!(matches!(rogue[0], ResourceStatus::ManualNew { .. }));
}

async fn mock_reads(server: &MockServer, networks: serde_json::Value) {
    Mock::given(method("GET"))
        .and(path("/api/groups"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            { "id": "g1", "name": "prod" }
        ])))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/peers"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            { "id": "p1", "name": "gw" }
        ])))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/networks"))
        .respond_with(ResponseTemplate::new(200).set_body_json(networks))
        .mount(server)
        .await;
}

#[tokio::test]
async fn creates_network_with_resources_and_routers() {
    let server = MockServer::start().await;
    mock_reads(&server, json!([])).await;

    Mock::given(method("POST"))
        .and(path("/api/networks"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "n1", "name": "office", "description": "Office LAN",
            "routers": [], "resources": [], "policies": [], "routing_peers_count": 0
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/networks/n1/resources"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "r1", "name": "lan", "description": "Office subnet",
            "address": "192.168.1.0/24", "enabled": true,
            "groups": [{ "id": "g1", "name": "prod" }]
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/networks/n1/routers"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "rt1", "peer": "p1", "peer_groups": [],
            "metric": 100, "masquerade": true, "enabled": true
        })))
        .expect(1)
        .mount(&server)
        .await;

    let client = common::client_for(&server.uri()).await;
    let mut ledger = Ledger::default();
    let report = apply(&client, &server_at(network()), &tool("review"), &mut ledger)
        .await
        .unwrap();

    assert_eq!(report.added(), 1);
    assert_eq!(
        ledger
            .entry(&Ledger::key(KIND_NETWORK, "office"))
            .unwrap()
            .decision,
        Decision::Applied
    );

    let requests = server.received_requests().await.unwrap();
    let resource_post = requests
        .iter()
        .find(|r| r.method.as_str() == "POST" && r.url.path() == "/api/networks/n1/resources")
        .expect("resource POST");
    let body: serde_json::Value = serde_json::from_slice(&resource_post.body).unwrap();
    assert_eq!(body["groups"], json!(["g1"]));
    assert_eq!(body["address"], json!("192.168.1.0/24"));

    let router_post = requests
        .iter()
        .find(|r| r.method.as_str() == "POST" && r.url.path() == "/api/networks/n1/routers")
        .expect("router POST");
    let body: serde_json::Value = serde_json::from_slice(&router_post.body).unwrap();
    assert_eq!(body["peer"], json!("p1"));
    assert_eq!(body["metric"], json!(100));
}

fn server_at(network: Network) -> ServerConfig {
    server_config(vec![network])
}

#[tokio::test]
async fn restores_drifted_network_in_reject_mode() {
    let server = MockServer::start().await;
    mock_reads(
        &server,
        json!([{
            "id": "n1", "name": "office", "description": "drifted",
            "routers": ["rt1"], "resources": ["r1"], "policies": [], "routing_peers_count": 1
        }]),
    )
    .await;
    Mock::given(method("GET"))
        .and(path("/api/networks/n1/resources"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([{
            "id": "r1", "name": "lan", "description": "Office subnet",
            "address": "10.0.0.0/8", "enabled": true,
            "groups": [{ "id": "g1", "name": "prod" }]
        }])))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/networks/n1/routers"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([{
            "id": "rt1", "peer": "p1", "peer_groups": [],
            "metric": 200, "masquerade": true, "enabled": true
        }])))
        .mount(&server)
        .await;

    Mock::given(method("PUT"))
        .and(path("/api/networks/n1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "n1", "name": "office", "description": "Office LAN",
            "routers": ["rt1"], "resources": ["r1"], "policies": [], "routing_peers_count": 1
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path("/api/networks/n1/resources/r1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "r1", "name": "lan", "description": "Office subnet",
            "address": "192.168.1.0/24", "enabled": true,
            "groups": [{ "id": "g1", "name": "prod" }]
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path("/api/networks/n1/routers/rt1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "rt1", "peer": "p1", "peer_groups": [],
            "metric": 100, "masquerade": true, "enabled": true
        })))
        .expect(1)
        .mount(&server)
        .await;

    let client = common::client_for(&server.uri()).await;
    let mut ledger = Ledger::default();
    let report = apply(&client, &server_at(network()), &tool("reject"), &mut ledger)
        .await
        .unwrap();

    assert_eq!(report.added(), 1, "restored network counts as added");
    assert_eq!(
        ledger
            .entry(&Ledger::key(KIND_NETWORK, "office"))
            .unwrap()
            .decision,
        Decision::Applied
    );
}

#[tokio::test]
async fn reject_mode_does_not_delete_a_manual_network() {
    let server = MockServer::start().await;
    mock_reads(
        &server,
        json!([{
            "id": "n9", "name": "rogue", "description": "",
            "routers": [], "resources": [], "policies": [], "routing_peers_count": 0
        }]),
    )
    .await;
    Mock::given(method("GET"))
        .and(path("/api/networks/n9/resources"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/networks/n9/routers"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;

    let client = common::client_for(&server.uri()).await;
    let mut ledger = Ledger::default();
    let report = apply(
        &client,
        &server_config(vec![]),
        &tool("reject"),
        &mut ledger,
    )
    .await
    .unwrap();

    assert_eq!(report.kept(), 1);
    assert_eq!(report.deleted(), 0);
}

#[tokio::test]
async fn discard_decision_deletes_a_manual_network() {
    let server = MockServer::start().await;
    mock_reads(
        &server,
        json!([{
            "id": "n9", "name": "rogue", "description": "",
            "routers": [], "resources": [], "policies": [], "routing_peers_count": 0
        }]),
    )
    .await;
    Mock::given(method("GET"))
        .and(path("/api/networks/n9/resources"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/networks/n9/routers"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/api/networks/n9"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;

    let mut ledger = Ledger::default();
    let mut entry = Entry::new();
    entry.decision = Decision::Discard;
    ledger
        .resources
        .insert(Ledger::key(KIND_NETWORK, "rogue"), entry);

    let client = common::client_for(&server.uri()).await;
    let report = apply(
        &client,
        &server_config(vec![]),
        &tool("review"),
        &mut ledger,
    )
    .await
    .unwrap();

    assert_eq!(report.deleted(), 1);
}
