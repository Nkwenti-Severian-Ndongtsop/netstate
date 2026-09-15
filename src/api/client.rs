use std::time::Duration;

use reqwest::{Client, Method};

use crate::api::errors::ApiError;
use crate::config::tool::NetbirdConfig;

/// Per-request timeout applied to every API call.
const DEFAULT_TIMEOUT_SECS: u64 = 30;

/// Thin, reusable transport around the NetBird management API.
///
/// Owns the HTTP client, base URL, and authentication token. Resource
/// concerns (groups, peers, policies) live in sibling modules that use the
/// `get_json` / `post_json` / `put_json` / `delete` helpers from `transport`.
///
/// Retrying and error normalization are centralized in `transport.rs` so
/// that every resource type gets the same behaviour for free.
#[derive(Clone)]
pub struct NetBirdClient {
    pub(crate) http: Client,
    pub(crate) base_url: String,
    pub(crate) token: String,
}

impl NetBirdClient {
    /// Build a client from the tool config.
    ///
    /// Resolves the API base URL and token (`NETBIRD_API_TOKEN` env var takes
    /// precedence over the config file) and fails fast if no token is
    /// available. No network activity happens here.
    pub fn new(config: &NetbirdConfig) -> Result<Self, ApiError> {
        let base_url = config.base_url();
        let token = config.resolve_token().ok_or(ApiError::MissingToken {
            env: "NETBIRD_API_TOKEN",
        })?;

        let http = Client::builder()
            .timeout(Duration::from_secs(DEFAULT_TIMEOUT_SECS))
            .user_agent(concat!("netstate/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|e| ApiError::ConnectionFailed {
                url: base_url.clone(),
                source: e,
            })?;

        tracing::debug!(base_url = %base_url, "NetBird API client created");

        Ok(Self {
            http,
            base_url,
            token,
        })
    }

    /// Verify connectivity and credentials against the API.
    ///
    /// Sends a lightweight authenticated GET and returns `Ok(())` on success.
    /// Useful for setup checks and tests.
    #[allow(dead_code)] // used by tests; candidate for a `netstate ping` command later
    pub async fn ping(&self) -> Result<(), ApiError> {
        self.send(Method::GET, "/api/networks", "network", None, None)
            .await?;
        tracing::info!("API connection verified");
        Ok(())
    }
}
