use serde::{Deserialize, Deserializer, Serialize};

use crate::api::client::NetBirdClient;
use crate::api::errors::ApiError;

fn de_vec_or_empty<'de, T, D>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Option::<Vec<T>>::deserialize(deserializer).map(Option::unwrap_or_default)
}

/// A setup key as returned by list/update. The secret is masked or absent.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct SetupKeyDto {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default, rename = "type")]
    pub key_type: String,
    #[serde(default, deserialize_with = "de_vec_or_empty")]
    pub auto_groups: Vec<String>,
    #[serde(default)]
    pub usage_limit: u32,
    #[serde(default)]
    pub ephemeral: bool,
    #[serde(default)]
    pub allow_extra_dns_labels: bool,
    #[serde(default)]
    pub revoked: bool,
    #[serde(default)]
    pub valid: bool,
    #[serde(default)]
    pub state: String,
}

/// A newly created setup key. `key` is the plaintext secret and is only
/// returned at creation time.
#[derive(Debug, Clone, Deserialize)]
pub struct SetupKeyClearDto {
    #[serde(flatten)]
    pub setup_key: SetupKeyDto,
    #[serde(default)]
    pub key: String,
}

/// Request payload for creating a setup key. `auto_groups` are group ids.
#[derive(Debug, Clone, Serialize)]
pub struct CreateSetupKeyRequest {
    pub name: String,
    #[serde(rename = "type")]
    pub key_type: String,
    pub expires_in: u64,
    pub auto_groups: Vec<String>,
    pub usage_limit: u32,
    pub ephemeral: bool,
    pub allow_extra_dns_labels: bool,
}

/// Request payload for updating a setup key. Only these fields are mutable.
#[derive(Debug, Clone, Serialize)]
pub struct UpdateSetupKeyRequest {
    pub revoked: bool,
    pub auto_groups: Vec<String>,
}

impl NetBirdClient {
    /// Fetch all setup keys. Secrets are masked/absent.
    pub async fn list_setup_keys(&self) -> Result<Vec<SetupKeyDto>, ApiError> {
        self.get_json("/api/setup-keys", crate::resources::KIND_SETUP_KEY, None)
            .await
    }

    /// Create a setup key and return its plaintext secret.
    ///
    /// There is deliberately no parse-error recovery path: a create whose
    /// response cannot be parsed may have produced a key whose secret is now
    /// unrecoverable, so the error is surfaced instead of silently retrying.
    pub async fn create_setup_key(
        &self,
        request: &CreateSetupKeyRequest,
    ) -> Result<SetupKeyClearDto, ApiError> {
        self.post_json(
            "/api/setup-keys",
            crate::resources::KIND_SETUP_KEY,
            None,
            request,
        )
        .await
    }

    /// Update a setup key's revocation and auto-groups.
    pub async fn update_setup_key(
        &self,
        id: &str,
        request: &UpdateSetupKeyRequest,
    ) -> Result<SetupKeyDto, ApiError> {
        let path = format!("/api/setup-keys/{id}");
        self.put_json(&path, crate::resources::KIND_SETUP_KEY, Some(id), request)
            .await
    }

    /// Delete a setup key by id.
    pub async fn delete_setup_key(&self, id: &str) -> Result<(), ApiError> {
        let path = format!("/api/setup-keys/{id}");
        self.delete(&path, crate::resources::KIND_SETUP_KEY, Some(id))
            .await
    }
}
