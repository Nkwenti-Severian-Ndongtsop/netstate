use serde::Deserialize;

use crate::api::client::NetBirdClient;
use crate::api::errors::ApiError;

/// A group reference as nested inside a peer response.
///
/// Only `name` is needed for membership reconciliation; the rest of the
/// group object is ignored by serde.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PeerGroupRef {
    pub id: String,
    pub name: String,
}

/// A peer as returned by the NetBird management API.
///
/// Only the fields netstate relies on are modeled; unknown fields in the API
/// response are ignored by serde, so additions upstream won't break the parse.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PeerDto {
    pub id: String,
    pub name: String,
    /// The groups this peer currently belongs to.
    #[serde(default)]
    pub groups: Vec<PeerGroupRef>,
}

impl NetBirdClient {
    /// Fetch all peers in the organization.
    ///
    /// v0.3 only reads peers — peers are never created, moved, or deleted by
    /// netstate. Membership is reconciled by writing each declared group's
    /// peer list via the group API.
    pub async fn list_peers(&self) -> Result<Vec<PeerDto>, ApiError> {
        self.get_json("/api/peers", "peer", None).await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::tool::NetbirdConfig;
    use serde_json::json;
    use wiremock::matchers::{method, path};
    use wiremock::{Mock, MockServer, ResponseTemplate};

    fn client_for(base_url: &str) -> NetBirdClient {
        let config = NetbirdConfig {
            management_url: Some(base_url.to_string()),
            api_token: Some("test-token".to_string()),
        };
        NetBirdClient::new(&config).expect("client should build when a token is present")
    }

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

        let peers = client_for(&server.uri()).list_peers().await.unwrap();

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

        let err = client_for(&server.uri()).list_peers().await.unwrap_err();
        assert!(matches!(err, ApiError::HttpError { status: 500, .. }));
    }
}
