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
