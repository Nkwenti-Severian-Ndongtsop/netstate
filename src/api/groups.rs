use serde::{Deserialize, Serialize};

use crate::api::client::NetBirdClient;
use crate::api::errors::ApiError;

/// A group as returned by the NetBird management API.
///
/// Only the fields netstate relies on are modeled; unknown fields in the API
/// response are ignored by serde, so additions upstream won't break the parse.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct GroupDto {
    pub id: String,
    pub name: String,
}

/// Request payload for creating or updating a group.
///
/// `peers` is omitted from the wire format when empty. NetBird's group API
/// has no description field, so declared descriptions stay local metadata
/// for now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GroupRequest {
    pub name: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub peers: Vec<String>,
}

impl NetBirdClient {
    /// Fetch all groups in the organization.
    pub async fn list_groups(&self) -> Result<Vec<GroupDto>, ApiError> {
        self.get_json("/api/groups", "group", None).await
    }

    /// Create a group.
    ///
    /// The NetBird API can return a body that fails to parse even though the
    /// create succeeded server-side. In that case the created group is looked
    /// up by name so `apply` does not strand it as an untracked resource.
    pub async fn create_group(&self, group: &GroupRequest) -> Result<GroupDto, ApiError> {
        match self.post_json("/api/groups", "group", None, group).await {
            Ok(dto) => Ok(dto),
            Err(ApiError::ResponseParseError { url, details }) => {
                let groups = self.list_groups().await?;
                groups
                    .into_iter()
                    .find(|g| g.name == group.name)
                    .ok_or(ApiError::ResponseParseError { url, details })
            }
            Err(other) => Err(other),
        }
    }

    /// Replace a group's configuration by ID.
    ///
    /// Used by v0.3 to reconcile the group's peer membership with the
    /// declared `groups[].peers` list.
    pub async fn update_group(&self, id: &str, group: &GroupRequest) -> Result<GroupDto, ApiError> {
        let path = format!("/api/groups/{id}");
        self.put_json(&path, "group", Some(id), group).await
    }

    /// Delete a group by ID.
    ///
    /// Used by the `review discard` path for manual-only groups.
    pub async fn delete_group(&self, id: &str) -> Result<(), ApiError> {
        let path = format!("/api/groups/{id}");
        self.delete(&path, "group", Some(id)).await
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

        let groups = client_for(&server.uri()).list_groups().await.unwrap();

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

        let err = client_for(&server.uri()).list_groups().await.unwrap_err();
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

        let err = client_for(&server.uri()).list_groups().await.unwrap_err();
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

        let client = client_for(&server.uri());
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

        let created = client_for(&server.uri())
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

        let err = client_for(&server.uri())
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

        let groups = client_for(&server.uri()).list_groups().await.unwrap();
        assert_eq!(groups.len(), 1);

        let requests = server.received_requests().await.unwrap();
        assert_eq!(requests.len(), 3);
    }
}
