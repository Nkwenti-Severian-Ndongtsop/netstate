use serde::{Deserialize, Deserializer, Serialize};

use crate::api::client::NetBirdClient;
use crate::api::errors::ApiError;
use crate::resources::nameserver_group::Nameserver;

fn de_vec_or_empty<'de, T, D>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Option::<Vec<T>>::deserialize(deserializer).map(Option::unwrap_or_default)
}

/// A nameserver group as returned by the NetBird management API.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct NameserverGroupDto {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default, deserialize_with = "de_vec_or_empty")]
    pub nameservers: Vec<Nameserver>,
    #[serde(default)]
    pub enabled: bool,
    /// Distribution group ids.
    #[serde(default, deserialize_with = "de_vec_or_empty")]
    pub groups: Vec<String>,
    #[serde(default)]
    pub primary: bool,
    #[serde(default, deserialize_with = "de_vec_or_empty")]
    pub domains: Vec<String>,
    #[serde(default)]
    pub search_domains_enabled: bool,
}

/// Request payload for creating or updating a nameserver group.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NameserverGroupRequest {
    pub name: String,
    pub description: String,
    pub nameservers: Vec<Nameserver>,
    pub enabled: bool,
    /// Distribution group ids.
    pub groups: Vec<String>,
    pub primary: bool,
    pub domains: Vec<String>,
    pub search_domains_enabled: bool,
}

impl NetBirdClient {
    /// Fetch all nameserver groups.
    pub async fn list_nameserver_groups(&self) -> Result<Vec<NameserverGroupDto>, ApiError> {
        self.get_json(
            "/api/dns/nameservers",
            crate::resources::KIND_NAMESERVER_GROUP,
            None,
        )
        .await
    }

    /// Create a nameserver group. Falls back to a name lookup if the create
    /// response cannot be parsed even though it succeeded server-side.
    pub async fn create_nameserver_group(
        &self,
        request: &NameserverGroupRequest,
    ) -> Result<NameserverGroupDto, ApiError> {
        match self
            .post_json(
                "/api/dns/nameservers",
                crate::resources::KIND_NAMESERVER_GROUP,
                None,
                request,
            )
            .await
        {
            Ok(dto) => Ok(dto),
            Err(ApiError::ResponseParseError { url, details }) => {
                let groups = self.list_nameserver_groups().await?;
                groups
                    .into_iter()
                    .find(|group| group.name == request.name)
                    .ok_or(ApiError::ResponseParseError { url, details })
            }
            Err(other) => Err(other),
        }
    }

    /// Replace a nameserver group by id.
    pub async fn update_nameserver_group(
        &self,
        id: &str,
        request: &NameserverGroupRequest,
    ) -> Result<NameserverGroupDto, ApiError> {
        let path = format!("/api/dns/nameservers/{id}");
        self.put_json(
            &path,
            crate::resources::KIND_NAMESERVER_GROUP,
            Some(id),
            request,
        )
        .await
    }

    /// Delete a nameserver group by id.
    pub async fn delete_nameserver_group(&self, id: &str) -> Result<(), ApiError> {
        let path = format!("/api/dns/nameservers/{id}");
        self.delete(&path, crate::resources::KIND_NAMESERVER_GROUP, Some(id))
            .await
    }
}
