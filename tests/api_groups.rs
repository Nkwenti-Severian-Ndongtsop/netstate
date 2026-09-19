mod common;

use netstate::api::errors::ApiError;
use netstate::api::groups::{GroupDto, GroupRequest};
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn list_groups_parses_api_response() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/groups"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            { "id": "g1", "name": "devs", "peers_count": 2 },
            { "id": "g2", "name": "ops" }
        ])))
        .mount(&server)
        .await;

    let groups = common::client_for(&server.uri())
        .await
        .list_groups()
        .await
        .unwrap();

    assert_eq!(
        groups,
        vec![
            GroupDto {
                id: "g1".into(),
                name: "devs".into(),
            },
            GroupDto {
                id: "g2".into(),
                name: "ops".into(),
            },
        ]
    );
}

#[tokio::test]
async fn list_groups_maps_http_error() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/groups"))
        .respond_with(ResponseTemplate::new(500).set_body_string("boom"))
        .mount(&server)
        .await;

    let err = common::client_for(&server.uri())
        .await
        .list_groups()
        .await
        .unwrap_err();
    assert!(matches!(err, ApiError::HttpError { status: 500, .. }));
}

#[tokio::test]
async fn unauthorized_maps_to_auth_failed() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/groups"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;

    let err = common::client_for(&server.uri())
        .await
        .list_groups()
        .await
        .unwrap_err();
    assert!(matches!(err, ApiError::AuthFailed { status: 401, .. }));
}

#[tokio::test]
async fn create_group_sends_expected_payload_and_auth() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/groups"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({ "id": "g3", "name": "new-team" })),
        )
        .mount(&server)
        .await;

    let client = common::client_for(&server.uri()).await;
    let created = client
        .create_group(&GroupRequest {
            name: "new-team".into(),
            peers: vec![],
        })
        .await
        .unwrap();

    assert_eq!(
        created,
        GroupDto {
            id: "g3".into(),
            name: "new-team".into(),
        }
    );

    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 1);
    let req = &requests[0];

    let auth = req
        .headers
        .get("authorization")
        .expect("authorization header present")
        .to_str()
        .unwrap();
    assert_eq!(auth, "Token test-token");

    let body: serde_json::Value = serde_json::from_slice(&req.body).unwrap();
    assert_eq!(body["name"], "new-team");
    assert!(body.get("peers").is_none(), "empty peers should be omitted");
}

#[tokio::test]
async fn create_recovers_after_unparseable_success_body() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/groups"))
        .respond_with(ResponseTemplate::new(200).set_body_string("not-json{"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/groups"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            { "id": "g3", "name": "new-team" }
        ])))
        .mount(&server)
        .await;

    let created = common::client_for(&server.uri())
        .await
        .create_group(&GroupRequest {
            name: "new-team".into(),
            peers: vec![],
        })
        .await
        .unwrap();

    assert_eq!(
        created,
        GroupDto {
            id: "g3".into(),
            name: "new-team".into(),
        }
    );
    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 2, "POST then recovery GET lookup");
    assert!(requests
        .iter()
        .all(|r| r.method.as_str() == "POST" || r.method.as_str() == "GET"));
}

#[tokio::test]
async fn create_keeps_parse_error_when_lookup_finds_nothing() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/groups"))
        .respond_with(ResponseTemplate::new(200).set_body_string("not-json{"))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/groups"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;

    let err = common::client_for(&server.uri())
        .await
        .create_group(&GroupRequest {
            name: "new-team".into(),
            peers: vec![],
        })
        .await
        .unwrap_err();
    assert!(matches!(err, ApiError::ResponseParseError { .. }));
}

#[tokio::test]
async fn retries_transient_failures() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/groups"))
        .respond_with(ResponseTemplate::new(429))
        .up_to_n_times(2)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/groups"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            { "id": "g1", "name": "devs" }
        ])))
        .mount(&server)
        .await;

    let groups = common::client_for(&server.uri())
        .await
        .list_groups()
        .await
        .unwrap();
    assert_eq!(groups.len(), 1);

    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 3);
}
