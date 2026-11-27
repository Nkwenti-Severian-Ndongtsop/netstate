mod common;

use netstate::api::setup_keys::CreateSetupKeyRequest;
use serde_json::json;
use wiremock::matchers::{body_json, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn request() -> CreateSetupKeyRequest {
    CreateSetupKeyRequest {
        name: "ci".to_string(),
        key_type: "reusable".to_string(),
        expires_in: 2592000,
        auto_groups: vec!["g1".to_string()],
        usage_limit: 0,
        ephemeral: true,
        allow_extra_dns_labels: false,
    }
}

fn dto_body() -> serde_json::Value {
    json!({
        "id": "sk1",
        "name": "ci",
        "type": "reusable",
        "expires": "2027-01-01T00:00:00Z",
        "valid": true,
        "revoked": false,
        "used_times": 0,
        "last_used": "",
        "state": "valid",
        "auto_groups": ["g1"],
        "updated_at": "",
        "usage_limit": 0,
        "ephemeral": true,
        "allow_extra_dns_labels": false
    })
}

#[tokio::test]
async fn lists_setup_keys() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/setup-keys"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([dto_body()])))
        .expect(1)
        .mount(&server)
        .await;

    let keys = common::client_for(&server.uri())
        .await
        .list_setup_keys()
        .await
        .unwrap();
    assert_eq!(keys.len(), 1);
    assert_eq!(keys[0].name, "ci");
    assert_eq!(keys[0].auto_groups, vec!["g1".to_string()]);
}

#[tokio::test]
async fn create_returns_plaintext_once() {
    let server = MockServer::start().await;
    let mut created = dto_body();
    created["key"] = json!("SECRET-KEY");
    Mock::given(method("POST"))
        .and(path("/api/setup-keys"))
        .and(body_json(request()))
        .respond_with(ResponseTemplate::new(200).set_body_json(created))
        .expect(1)
        .mount(&server)
        .await;

    let created = common::client_for(&server.uri())
        .await
        .create_setup_key(&request())
        .await
        .unwrap();
    assert_eq!(created.key, "SECRET-KEY");
    assert_eq!(created.setup_key.id, "sk1");
}

#[tokio::test]
async fn update_and_delete() {
    let server = MockServer::start().await;
    let update = netstate::api::setup_keys::UpdateSetupKeyRequest {
        revoked: true,
        auto_groups: vec!["g1".to_string()],
    };

    Mock::given(method("PUT"))
        .and(path("/api/setup-keys/sk1"))
        .and(body_json(&update))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "sk1", "name": "ci", "revoked": true, "auto_groups": ["g1"]
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/api/setup-keys/sk1"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;

    let client = common::client_for(&server.uri()).await;
    let updated = client.update_setup_key("sk1", &update).await.unwrap();
    assert!(updated.revoked);
    client.delete_setup_key("sk1").await.unwrap();
}
