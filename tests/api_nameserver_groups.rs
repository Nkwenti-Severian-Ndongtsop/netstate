mod common;

use netstate::api::nameserver_groups::NameserverGroupRequest;
use netstate::resources::nameserver_group::{Nameserver, NameserverType};
use serde_json::json;
use wiremock::matchers::{body_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn nameservers() -> Vec<Nameserver> {
    vec![Nameserver {
        ip: "8.8.8.8".to_string(),
        ns_type: NameserverType::Udp,
        port: 53,
    }]
}

fn dto_body() -> serde_json::Value {
    json!({
        "id": "nsg1",
        "name": "google",
        "description": "Google DNS",
        "nameservers": [{ "ip": "8.8.8.8", "ns_type": "udp", "port": 53 }],
        "enabled": true,
        "groups": ["g1"],
        "primary": true,
        "domains": [],
        "search_domains_enabled": false
    })
}

fn request() -> NameserverGroupRequest {
    NameserverGroupRequest {
        name: "google".to_string(),
        description: "Google DNS".to_string(),
        nameservers: nameservers(),
        enabled: true,
        groups: vec!["g1".to_string()],
        primary: true,
        domains: vec![],
        search_domains_enabled: false,
    }
}

#[tokio::test]
async fn lists_nameserver_groups() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/dns/nameservers"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([dto_body()])))
        .expect(1)
        .mount(&server)
        .await;

    let groups = common::client_for(&server.uri())
        .await
        .list_nameserver_groups()
        .await
        .unwrap();

    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].name, "google");
    assert_eq!(groups[0].groups, vec!["g1".to_string()]);
    assert_eq!(groups[0].nameservers[0].port, 53);
}

#[tokio::test]
async fn create_update_delete() {
    let server = MockServer::start().await;
    let request = request();

    Mock::given(method("POST"))
        .and(path("/api/dns/nameservers"))
        .and(body_json(&request))
        .respond_with(ResponseTemplate::new(200).set_body_json(dto_body()))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path("/api/dns/nameservers/nsg1"))
        .and(body_json(&request))
        .respond_with(ResponseTemplate::new(200).set_body_json(dto_body()))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/api/dns/nameservers/nsg1"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;

    let client = common::client_for(&server.uri()).await;
    assert_eq!(
        client.create_nameserver_group(&request).await.unwrap().id,
        "nsg1"
    );
    assert_eq!(
        client
            .update_nameserver_group("nsg1", &request)
            .await
            .unwrap()
            .name,
        "google"
    );
    client.delete_nameserver_group("nsg1").await.unwrap();
}
