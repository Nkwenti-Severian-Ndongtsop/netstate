mod common;

use netstate::api::policies::{
    GroupRef, PolicyDto, PolicyRequest, PolicyRuleDto, PolicyRuleRequest,
};
use netstate::resources::policy::{PolicyAction, PolicyProtocol, PortRange};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn policy_dto(id: &str) -> PolicyDto {
    PolicyDto {
        id: id.to_string(),
        name: "allow-web".to_string(),
        description: String::new(),
        enabled: true,
        rules: vec![PolicyRuleDto {
            id: "rule-1".to_string(),
            name: "web".to_string(),
            description: String::new(),
            enabled: true,
            action: "accept".to_string(),
            bidirectional: false,
            protocol: "tcp".to_string(),
            ports: vec![],
            port_ranges: vec![PortRange {
                start: 443,
                end: 443,
            }],
            sources: vec![GroupRef {
                id: "g-1".to_string(),
                name: "admins".to_string(),
            }],
            destinations: vec![GroupRef {
                id: "g-2".to_string(),
                name: "prod".to_string(),
            }],
        }],
        source_posture_checks: vec![],
    }
}

fn rule_request() -> PolicyRuleRequest {
    PolicyRuleRequest {
        name: "web".to_string(),
        description: String::new(),
        enabled: true,
        action: PolicyAction::Accept,
        bidirectional: false,
        protocol: PolicyProtocol::Tcp,
        port_ranges: vec![PortRange {
            start: 443,
            end: 443,
        }],
        sources: vec!["admins".to_string()],
        destinations: vec!["prod".to_string()],
    }
}

#[test]
fn null_array_fields_deserialize_as_empty() {
    let json = r#"{
        "id": "p-1",
        "name": "allow-web",
        "enabled": true,
        "rules": [{
            "id": "r-1",
            "name": "web",
            "enabled": true,
            "action": "accept",
            "bidirectional": false,
            "protocol": "tcp",
            "ports": null,
            "port_ranges": null,
            "sources": null,
            "destinations": null
        }]
    }"#;
    let dto: PolicyDto = serde_json::from_str(json).unwrap();
    assert!(dto.rules[0].sources.is_empty());
    assert!(dto.rules[0].destinations.is_empty());
    assert!(dto.rules[0].ports.is_empty());
    assert!(dto.rules[0].port_ranges.is_empty());
}

#[tokio::test]
async fn list_policies() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/policies"))
        .respond_with(ResponseTemplate::new(200).set_body_json(vec![policy_dto("p-1")]))
        .expect(1)
        .mount(&server)
        .await;

    let policies = common::client_for(&server.uri())
        .await
        .list_policies()
        .await
        .unwrap();
    assert_eq!(policies.len(), 1);
    assert_eq!(policies[0].name, "allow-web");
    assert_eq!(
        policies[0].rules[0].port_ranges,
        vec![PortRange {
            start: 443,
            end: 443
        }]
    );
}

#[tokio::test]
async fn create_and_update_use_port_ranges_without_rule_ids() {
    let server = MockServer::start().await;

    let request = PolicyRequest {
        name: "allow-web".to_string(),
        description: String::new(),
        enabled: true,
        source_posture_checks: vec![],
        rules: vec![rule_request()],
    };

    let body = serde_json::to_value(&request).unwrap();
    assert_eq!(
        body["rules"][0]["port_ranges"],
        serde_json::json!([{"start": 443, "end": 443}])
    );
    assert!(body["rules"][0].get("id").is_none());
    assert!(body["rules"][0].get("ports").is_none());
    assert!(body["source_posture_checks"].is_array());
    assert_eq!(body["rules"][0]["protocol"], "tcp");

    Mock::given(method("POST"))
        .and(path("/api/policies"))
        .and(wiremock::matchers::body_json(&request))
        .respond_with(ResponseTemplate::new(200).set_body_json(policy_dto("p-1")))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path("/api/policies/p-1"))
        .and(wiremock::matchers::body_json(&request))
        .respond_with(ResponseTemplate::new(200).set_body_json(policy_dto("p-1")))
        .expect(1)
        .mount(&server)
        .await;

    let c = common::client_for(&server.uri()).await;
    c.create_policy(&request).await.unwrap();
    c.update_policy("p-1", &request).await.unwrap();
}

#[tokio::test]
async fn create_recovers_after_unparseable_success_body() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/policies"))
        .respond_with(ResponseTemplate::new(200).set_body_string("not-json{"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/policies"))
        .respond_with(ResponseTemplate::new(200).set_body_json(vec![policy_dto("p-1")]))
        .mount(&server)
        .await;

    let request = PolicyRequest {
        name: "allow-web".to_string(),
        description: String::new(),
        enabled: true,
        source_posture_checks: vec![],
        rules: vec![rule_request()],
    };

    let created = common::client_for(&server.uri())
        .await
        .create_policy(&request)
        .await
        .unwrap();
    assert_eq!(created.id, "p-1");
    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 2, "POST then recovery GET lookup");
}

#[tokio::test]
async fn delete_policy() {
    let server = MockServer::start().await;
    Mock::given(method("DELETE"))
        .and(path("/api/policies/p-1"))
        .respond_with(ResponseTemplate::new(200))
        .expect(1)
        .mount(&server)
        .await;

    common::client_for(&server.uri())
        .await
        .delete_policy("p-1")
        .await
        .unwrap();
}
