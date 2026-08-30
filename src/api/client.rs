use reqwest::Client;

use crate::api::errors::ApiError;
use crate::config::tool::NetbirdConfig;

/// Thin async wrapper around the NetBird management API.
///
/// Responsible for fetching live state and pushing create/update/delete
/// calls. Does not handle diffing or state tracking — those live in
/// their own modules.
#[allow(dead_code)]
pub struct NetBirdClient {
    http: Client,
    base_url: String,
    token: Option<String>,
}

#[allow(dead_code)]
impl NetBirdClient {
    /// Create a new client from the tool config's `netbird` section.
    ///
    /// Reads the API token from the `NETBIRD_API_TOKEN` env var first,
    /// falling back to the config file value.
    pub fn new(config: &NetbirdConfig) -> Result<Self, ApiError> {
        let base_url = config
            .management_url
            .clone()
            .unwrap_or_else(|| "https://api.netbird.io".to_string());

        let token = std::env::var("NETBIRD_API_TOKEN")
            .ok()
            .or_else(|| config.api_token.clone());

        tracing::debug!(base_url = %base_url, has_token = token.is_some(), "creating API client");

        let http = Client::builder()
            .timeout(std::time::Duration::from_secs(30))
            .build()
            .map_err(|e| ApiError::ConnectionFailed {
                url: base_url.clone(),
                source: e,
            })?;

        Ok(Self {
            http,
            base_url,
            token,
        })
    }

    /// Test connectivity to the NetBird API.
    ///
    /// Sends a lightweight request to verify the URL is reachable and
    /// credentials are valid. Returns Ok(()) on success.
    pub async fn ping(&self) -> Result<(), ApiError> {
        let url = format!("{}/api/networks", self.base_url);
        let mut req = self.http.get(&url);

        if let Some(token) = &self.token {
            req = req.bearer_auth(token);
        }

        let resp = req.send().await.map_err(|e| ApiError::ConnectionFailed {
            url: url.clone(),
            source: e,
        })?;

        let status = resp.status();
        if status == reqwest::StatusCode::UNAUTHORIZED {
            return Err(ApiError::AuthFailed {
                url,
                status: status.as_u16(),
                detail: "the provided API token is invalid or expired".to_string(),
            });
        }

        if status.is_success() {
            tracing::info!("API connection verified successfully");
            Ok(())
        } else {
            Err(ApiError::HttpError {
                method: "GET".to_string(),
                url,
                status: status.as_u16(),
                body: resp.text().await.unwrap_or_default(),
            })
        }
    }
}
