mod common;

use netstate::api::networks::{NetworkRequest, NetworkResourceRequest, NetworkRouterRequest};
use serde_json::json;
use wiremock::matchers::{body_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn network_body() -> serde_json::Value {
    json!({
        "id": "n1",
        "routers": ["rt1"],
        "routing_peers_count": 1,
        "resources": ["r1"],
        "policies": [],
        "name": "office",
        "description": "Office LAN"
    })
}

fn resource_body() -> serde_json::Value {
    json!({
        "id": "r1",
        "type": "subnet",
        "groups": [{ "id": "g1", "name": "prod" }],
        "name": "lan",
        "description": "Office subnet",
        "address": "192.168.1.0/24",
        "enabled": true
    })
}

fn router_body() -> serde_json::Value {
    json!({
        "id": "rt1",
        "peer": "p1",
        "peer_groups": [],
        "metric": 100,
        "masquerade": true,
        "enabled": true
    })
}

#[tokio::test]
async fn lists_networks_with_nested_resources_and_routers() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/networks"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([network_body()])))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/networks/n1/resources"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([resource_body()])))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/networks/n1/routers"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([router_body()])))
        .expect(1)
        .mount(&server)
        .await;

    let live = common::client_for(&server.uri())
        .await
        .list_live_networks()
        .await
        .unwrap();

    assert_eq!(live.len(), 1);
    assert_eq!(live[0].network.name, "office");
    assert_eq!(live[0].resources[0].address, "192.168.1.0/24");
    assert_eq!(live[0].routers[0].peer.as_deref(), Some("p1"));
}

#[tokio::test]
async fn network_resource_and_router_crud() {
    let server = MockServer::start().await;
    let network = NetworkRequest {
        name: "office".to_string(),
        description: "Office LAN".to_string(),
    };
    let resource = NetworkResourceRequest {
        name: "lan".to_string(),
        description: "Office subnet".to_string(),
        address: "192.168.1.0/24".to_string(),
        enabled: true,
        groups: vec!["g1".to_string()],
    };
    let router = NetworkRouterRequest {
        peer: Some("p1".to_string()),
        peer_groups: vec![],
        metric: 100,
        masquerade: true,
        enabled: true,
    };

    Mock::given(method("POST"))
        .and(path("/api/networks"))
        .and(body_json(&network))
        .respond_with(ResponseTemplate::new(200).set_body_json(network_body()))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path("/api/networks/n1"))
        .and(body_json(&network))
        .respond_with(ResponseTemplate::new(200).set_body_json(network_body()))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/api/networks/n1"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/api/networks/n1/resources"))
        .and(body_json(&resource))
        .respond_with(ResponseTemplate::new(200).set_body_json(resource_body()))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path("/api/networks/n1/resources/r1"))
        .and(body_json(&resource))
        .respond_with(ResponseTemplate::new(200).set_body_json(resource_body()))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/api/networks/n1/resources/r1"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/api/networks/n1/routers"))
        .and(body_json(&router))
        .respond_with(ResponseTemplate::new(200).set_body_json(router_body()))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path("/api/networks/n1/routers/rt1"))
        .and(body_json(&router))
        .respond_with(ResponseTemplate::new(200).set_body_json(router_body()))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/api/networks/n1/routers/rt1"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;

    let client = common::client_for(&server.uri()).await;

    assert_eq!(client.create_network(&network).await.unwrap().id, "n1");
    assert_eq!(
        client.update_network("n1", &network).await.unwrap().name,
        "office"
    );
    assert_eq!(
        client
            .create_network_resource("n1", &resource)
            .await
            .unwrap()
            .id,
        "r1"
    );
    assert_eq!(
        client
            .update_network_resource("n1", "r1", &resource)
            .await
            .unwrap()
            .name,
        "lan"
    );
    assert_eq!(
        client
            .create_network_router("n1", &router)
            .await
            .unwrap()
            .id,
        "rt1"
    );
    assert_eq!(
        client
            .update_network_router("n1", "rt1", &router)
            .await
            .unwrap()
            .metric,
        100
    );

    client.delete_network_router("n1", "rt1").await.unwrap();
    client.delete_network_resource("n1", "r1").await.unwrap();
    client.delete_network("n1").await.unwrap();
}
