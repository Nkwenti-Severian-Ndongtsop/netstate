mod common;

use netstate::api::errors::ApiError;
use netstate::api::peers::{PeerDto, PeerGroupRef};
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

#[tokio::test]
async fn list_peers_parses_groups() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/peers"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {
                "id": "p1",
                "name": "web-01",
                "ip": "100.64.0.1",
                "connected": true,
                "groups": [
                    { "id": "g-a", "name": "prod-servers", "peers_count": 1 },
                    { "id": "g-b", "name": "web", "peers_count": 3 }
                ]
            },
            {
                "id": "p2",
                "name": "db-01",
                "groups": [],
                "country_code": "DE"
            }
        ])))
        .mount(&server)
        .await;

    let peers = common::client_for(&server.uri())
        .await
        .list_peers()
        .await
        .unwrap();

    assert_eq!(
        peers,
        vec![
            PeerDto {
                id: "p1".into(),
                name: "web-01".into(),
                groups: vec![
                    PeerGroupRef {
                        id: "g-a".into(),
                        name: "prod-servers".into(),
                    },
                    PeerGroupRef {
                        id: "g-b".into(),
                        name: "web".into(),
                    },
                ],
            },
            PeerDto {
                id: "p2".into(),
                name: "db-01".into(),
                groups: vec![],
            },
        ]
    );
}

#[tokio::test]
async fn list_peers_maps_http_error() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/peers"))
        .respond_with(ResponseTemplate::new(500).set_body_string("boom"))
        .mount(&server)
        .await;

    let err = common::client_for(&server.uri())
        .await
        .list_peers()
        .await
        .unwrap_err();
    assert!(matches!(err, ApiError::HttpError { status: 500, .. }));
}
