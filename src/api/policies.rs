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
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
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
    pub source_posture_checks: Vec<String>,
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
