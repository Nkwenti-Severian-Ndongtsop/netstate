mod common;

use netstate::api::posture_checks::PostureCheckRequest;
use netstate::resources::posture_check::{
    CheckAction, NbVersionCheck, PeerNetworkRangeCheck, PostureChecks,
};
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn checks() -> PostureChecks {
    PostureChecks {
        nb_version_check: Some(NbVersionCheck {
            min_version: "0.28.0".to_string(),
        }),
        peer_network_range_check: Some(PeerNetworkRangeCheck {
            ranges: vec!["10.0.0.0/8".to_string()],
            action: CheckAction::Allow,
        }),
        ..PostureChecks::default()
    }
}

fn dto_body() -> serde_json::Value {
    json!({
        "id": "pc-1",
        "name": "corporate",
        "description": "Corporate devices",
        "checks": {
            "nb_version_check": { "min_version": "0.28.0" },
            "peer_network_range_check": {
                "ranges": ["10.0.0.0/8"],
                "action": "allow"
            }
        }
    })
}

#[tokio::test]
async fn lists_posture_checks() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/posture-checks"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([dto_body()])))
        .expect(1)
        .mount(&server)
        .await;

    let checks = common::client_for(&server.uri())
        .await
        .list_posture_checks()
        .await
        .unwrap();

    assert_eq!(checks.len(), 1);
    assert_eq!(checks[0].name, "corporate");
    assert!(checks[0].checks.nb_version_check.is_some());
}

#[tokio::test]
async fn null_checks_deserialize_as_empty() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/posture-checks"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            { "id": "pc-1", "name": "empty", "description": "", "checks": null }
        ])))
        .mount(&server)
        .await;

    let checks = common::client_for(&server.uri())
        .await
        .list_posture_checks()
        .await
        .unwrap();

    assert!(checks[0].checks.is_empty());
}

#[tokio::test]
async fn create_update_and_delete() {
    let server = MockServer::start().await;
    let request = PostureCheckRequest {
        name: "corporate".to_string(),
        description: "Corporate devices".to_string(),
        checks: checks(),
    };

    Mock::given(method("POST"))
        .and(path("/api/posture-checks"))
        .and(wiremock::matchers::body_json(&request))
        .respond_with(ResponseTemplate::new(200).set_body_json(dto_body()))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path("/api/posture-checks/pc-1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(dto_body()))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/api/posture-checks/pc-1"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;

    let client = common::client_for(&server.uri()).await;
    let created = client.create_posture_check(&request).await.unwrap();
    assert_eq!(created.id, "pc-1");

    let updated = client.update_posture_check("pc-1", &request).await.unwrap();
    assert_eq!(updated.name, "corporate");

    client.delete_posture_check("pc-1").await.unwrap();
}
