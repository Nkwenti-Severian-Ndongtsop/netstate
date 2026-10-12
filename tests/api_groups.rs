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
async fn validation_error_maps_to_validation_with_message() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/groups"))
        .respond_with(
            ResponseTemplate::new(422)
                .set_body_json(json!({ "message": "group name shouldn't be empty", "code": 422 })),
        )
        .mount(&server)
        .await;

    let err = common::client_for(&server.uri())
        .await
        .create_group(&GroupRequest {
            name: "".into(),
            peers: vec![],
        })
        .await
        .unwrap_err();

    match err {
        ApiError::Validation {
            status, message, ..
        } => {
            assert_eq!(status, 422);
            assert_eq!(message, "group name shouldn't be empty");
        }
        other => panic!("expected Validation, got {other:?}"),
    }
}

#[tokio::test]
async fn conflict_maps_to_conflict_with_message() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/groups"))
        .respond_with(ResponseTemplate::new(409).set_body_json(json!({
            "message": "group with name prod-servers already exists",
            "code": 409
        })))
        .mount(&server)
        .await;

    let err = common::client_for(&server.uri())
        .await
        .create_group(&GroupRequest {
            name: "prod-servers".into(),
            peers: vec![],
        })
        .await
        .unwrap_err();

    match err {
        ApiError::Conflict {
            status, message, ..
        } => {
            assert_eq!(status, 409);
            assert_eq!(message, "group with name prod-servers already exists");
        }
        other => panic!("expected Conflict, got {other:?}"),
    }
}

#[tokio::test]
async fn auth_error_extracts_json_message() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/groups"))
        .respond_with(
            ResponseTemplate::new(401)
                .set_body_json(json!({ "message": "token invalid", "code": 401 })),
        )
        .mount(&server)
        .await;

    let err = common::client_for(&server.uri())
        .await
        .list_groups()
        .await
        .unwrap_err();

    match err {
        ApiError::AuthFailed {
            status, message, ..
        } => {
            assert_eq!(status, 401);
            assert_eq!(message, "token invalid");
        }
        other => panic!("expected AuthFailed, got {other:?}"),
    }
}

#[tokio::test]
async fn delete_missing_group_400_not_found_is_idempotent() {
    let server = MockServer::start().await;
    Mock::given(method("DELETE"))
        .and(path("/api/groups/ghost"))
        .respond_with(
            ResponseTemplate::new(400)
                .set_body_json(json!({ "message": "group: ghost not found", "code": 400 })),
        )
        .mount(&server)
        .await;

    // Deleting an already-absent group must be treated as success.
    common::client_for(&server.uri())
        .await
        .delete_group("ghost")
        .await
        .unwrap();
}

#[tokio::test]
async fn delete_missing_group_404_is_idempotent() {
    let server = MockServer::start().await;
    Mock::given(method("DELETE"))
        .and(path("/api/groups/ghost"))
        .respond_with(
            ResponseTemplate::new(404)
                .set_body_json(json!({ "message": "group: ghost not found", "code": 404 })),
        )
        .mount(&server)
        .await;

    common::client_for(&server.uri())
        .await
        .delete_group("ghost")
        .await
        .unwrap();
}

#[tokio::test]
async fn delete_missing_group_400_other_error_is_not_idempotent() {
    let server = MockServer::start().await;
    Mock::given(method("DELETE"))
        .and(path("/api/groups/ghost"))
        .respond_with(
            ResponseTemplate::new(400)
                .set_body_json(json!({ "message": "group is in use by a policy", "code": 400 })),
        )
        .mount(&server)
        .await;

    let err = common::client_for(&server.uri())
        .await
        .delete_group("ghost")
        .await
        .unwrap_err();
    assert!(matches!(err, ApiError::HttpError { status: 400, .. }));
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
