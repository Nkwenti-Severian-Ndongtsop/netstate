use serde::{Deserialize, Deserializer, Serialize};

use crate::api::client::NetBirdClient;
use crate::api::errors::ApiError;
use crate::resources::posture_check::PostureChecks;

/// Deserialize an optional `checks` object, tolerating `null` the way the
/// NetBird API echoes empty values.
fn de_checks_or_default<'de, D>(deserializer: D) -> Result<PostureChecks, D::Error>
where
    D: Deserializer<'de>,
{
    Option::<PostureChecks>::deserialize(deserializer).map(Option::unwrap_or_default)
}

/// A posture check as returned by the NetBird management API.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PostureCheckDto {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default, deserialize_with = "de_checks_or_default")]
    pub checks: PostureChecks,
}

/// Request payload for creating or updating a posture check.
#[derive(Debug, Clone, Serialize)]
pub struct PostureCheckRequest {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub checks: PostureChecks,
}

impl NetBirdClient {
    /// Fetch all posture checks in the organization.
    pub async fn list_posture_checks(&self) -> Result<Vec<PostureCheckDto>, ApiError> {
        self.get_json(
            "/api/posture-checks",
            crate::resources::KIND_POSTURE_CHECK,
            None,
        )
        .await
    }

    /// Create a posture check.
    ///
    /// The API can return a body that fails to parse even though the create
    /// succeeded server-side. In that case the created posture check is looked
    /// up by name so `apply` does not strand it as an untracked resource.
    pub async fn create_posture_check(
        &self,
        request: &PostureCheckRequest,
    ) -> Result<PostureCheckDto, ApiError> {
        match self
            .post_json(
                "/api/posture-checks",
                crate::resources::KIND_POSTURE_CHECK,
                None,
                request,
            )
            .await
        {
            Ok(dto) => Ok(dto),
            Err(ApiError::ResponseParseError { url, details }) => {
                let checks = self.list_posture_checks().await?;
                checks
                    .into_iter()
                    .find(|c| c.name == request.name)
                    .ok_or(ApiError::ResponseParseError { url, details })
            }
            Err(other) => Err(other),
        }
    }

    /// Replace a posture check by ID.
    pub async fn update_posture_check(
        &self,
        id: &str,
        request: &PostureCheckRequest,
    ) -> Result<PostureCheckDto, ApiError> {
        let path = format!("/api/posture-checks/{id}");
        self.put_json(
            &path,
            crate::resources::KIND_POSTURE_CHECK,
            Some(id),
            request,
        )
        .await
    }

    /// Delete a posture check by ID.
    pub async fn delete_posture_check(&self, id: &str) -> Result<(), ApiError> {
        let path = format!("/api/posture-checks/{id}");
        self.delete(&path, crate::resources::KIND_POSTURE_CHECK, Some(id))
            .await
    }
}
