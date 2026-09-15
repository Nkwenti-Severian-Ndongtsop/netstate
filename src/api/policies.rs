use serde::{Deserialize, Deserializer, Serialize};

use crate::api::client::NetBirdClient;
use crate::api::errors::ApiError;
use crate::resources::policy::{PolicyAction, PolicyProtocol, PortRange};

/// Deserialize an optional JSON array into a `Vec`, tolerating `null` the way
/// the NetBird API echoes empty collections on created policies.
fn de_vec_or_empty<'de, T, D>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Option::<Vec<T>>::deserialize(deserializer).map(Option::unwrap_or_default)
}

/// Reference to a group carried inside a policy rule's sources/destinations.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GroupRef {
    pub id: String,
    #[serde(default)]
    pub name: String,
}

/// Single rule as returned by the API.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PolicyRuleDto {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub enabled: bool,
    /// `accept` or `drop`.
    #[serde(default)]
    pub action: String,
    #[serde(default)]
    pub bidirectional: bool,
    /// `all`, `tcp`, `udp`, `icmp`, or `netbird-ssh`.
    #[serde(default)]
    pub protocol: String,
    #[serde(default, deserialize_with = "de_vec_or_empty")]
    pub ports: Vec<String>,
    #[serde(default, deserialize_with = "de_vec_or_empty")]
    pub port_ranges: Vec<PortRange>,
    #[serde(default, deserialize_with = "de_vec_or_empty")]
    pub sources: Vec<GroupRef>,
    #[serde(default, deserialize_with = "de_vec_or_empty")]
    pub destinations: Vec<GroupRef>,
}

/// A policy as returned by the API.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PolicyDto {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default, deserialize_with = "de_vec_or_empty")]
    pub rules: Vec<PolicyRuleDto>,
}

/// A rule as sent to the API.
///
/// `name` is mandatory on create; on update the API replaces the rule set
/// wholesale, so rule ids are deliberately omitted. Ports are always sent in
/// the normalized `port_ranges` form (single ports become start == end
/// ranges), which the API accepts for both create and update.
#[derive(Debug, Clone, Serialize)]
pub struct PolicyRuleRequest {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub enabled: bool,
    pub action: PolicyAction,
    #[serde(default)]
    pub bidirectional: bool,
    #[serde(default)]
    pub protocol: PolicyProtocol,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub port_ranges: Vec<PortRange>,
    pub sources: Vec<String>,
    pub destinations: Vec<String>,
}

/// A policy as sent to the API.
#[derive(Debug, Clone, Serialize)]
pub struct PolicyRequest {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub source_posture_checks: Vec<String>,
    pub rules: Vec<PolicyRuleRequest>,
}

impl NetBirdClient {
    /// List all policies.
    pub async fn list_policies(&self) -> Result<Vec<PolicyDto>, ApiError> {
        self.get_json("/api/policies", crate::resources::KIND_POLICY, None)
            .await
    }

    /// Create a policy.
    ///
    /// The NetBird API can return a body that fails to parse even though the
    /// create succeeded server-side. In that case the created policy is looked
    /// up by name so `apply` does not strand it as an untracked resource.
    pub async fn create_policy(&self, request: &PolicyRequest) -> Result<PolicyDto, ApiError> {
        match self
            .post_json(
                "/api/policies",
                crate::resources::KIND_POLICY,
                None,
                request,
            )
            .await
        {
            Ok(dto) => Ok(dto),
            Err(ApiError::ResponseParseError { url, details }) => {
                let policies = self.list_policies().await?;
                policies
                    .into_iter()
                    .find(|p| p.name == request.name)
                    .ok_or(ApiError::ResponseParseError { url, details })
            }
            Err(other) => Err(other),
        }
    }

    /// Replace a policy (rules are replaced wholesale; ids are not required).
    pub async fn update_policy(
        &self,
        id: &str,
        request: &PolicyRequest,
    ) -> Result<PolicyDto, ApiError> {
        let path = format!("/api/policies/{id}");
        self.put_json(&path, crate::resources::KIND_POLICY, Some(id), request)
            .await
    }

    /// Delete a policy.
    pub async fn delete_policy(&self, id: &str) -> Result<(), ApiError> {
        let path = format!("/api/policies/{id}");
        self.delete(&path, crate::resources::KIND_POLICY, Some(id))
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::client::NetBirdClient;
    use crate::config::tool::NetbirdConfig;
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
        }
    }

    async fn client(server: &MockServer) -> NetBirdClient {
        let config = NetbirdConfig {
            management_url: Some(server.uri().trim_end_matches('/').to_string()),
            api_token: Some("test-token".to_string()),
        };
        NetBirdClient::new(&config).expect("client setup")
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

        let policies = client(&server).await.list_policies().await.unwrap();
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
            rules: vec![PolicyRuleRequest {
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
            }],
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

        let c = client(&server).await;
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
            rules: vec![PolicyRuleRequest {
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
            }],
        };

        let created = client(&server).await.create_policy(&request).await.unwrap();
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

        client(&server).await.delete_policy("p-1").await.unwrap();
    }
}
