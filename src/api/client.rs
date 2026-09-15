use std::time::Duration;

use reqwest::{Client, Method, StatusCode};
use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::api::errors::ApiError;
use crate::config::tool::NetbirdConfig;

/// Per-request timeout applied to every API call.
const DEFAULT_TIMEOUT_SECS: u64 = 30;
/// Maximum number of attempts for a single logical request (original + retries).
const MAX_ATTEMPTS: u32 = 3;
/// Base backoff between retries, doubling per attempt (200ms, 400ms, ...).
const BASE_BACKOFF_MS: u64 = 200;
/// Upper bound on how long we are willing to sleep between retries.
const MAX_BACKOFF_MS: u64 = 5000;

/// Thin, reusable transport around the NetBird management API.
///
/// Owns the HTTP client, base URL, and authentication token. Resource
/// concerns (groups, peers, policies) live in sibling modules that use the
/// `get_json` / `post_json` / `put_json` / `delete` helpers here.
///
/// Retrying and error normalization are centralized in this one place so
/// that every resource type gets the same behaviour for free.
pub struct NetBirdClient {
    http: Client,
    base_url: String,
    token: String,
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

    /// GET `path` and deserialize the JSON body into `T`.
    pub(crate) async fn get_json<T: DeserializeOwned>(
        &self,
        path: &str,
        kind: &str,
        id: Option<&str>,
    ) -> Result<T, ApiError> {
        let resp = self.send(Method::GET, path, kind, id, None).await?;
        let url = resp.url().to_string();
        resp.json().await.map_err(|e| ApiError::ResponseParseError {
            url,
            details: e.to_string(),
        })
    }

    /// POST `path` with a JSON body and deserialize the response.
    pub(crate) async fn post_json<T: DeserializeOwned>(
        &self,
        path: &str,
        kind: &str,
        id: Option<&str>,
        body: &impl Serialize,
    ) -> Result<T, ApiError> {
        let value = serde_json::to_value(body).map_err(|e| ApiError::ResponseParseError {
            url: path.to_string(),
            details: format!("failed to serialize request body: {e}"),
        })?;
        let resp = self.send(Method::POST, path, kind, id, Some(value)).await?;
        let url = resp.url().to_string();
        resp.json().await.map_err(|e| ApiError::ResponseParseError {
            url,
            details: e.to_string(),
        })
    }

    /// PUT `path` with a JSON body and deserialize the response.
    pub(crate) async fn put_json<T: DeserializeOwned>(
        &self,
        path: &str,
        kind: &str,
        id: Option<&str>,
        body: &impl Serialize,
    ) -> Result<T, ApiError> {
        let value = serde_json::to_value(body).map_err(|e| ApiError::ResponseParseError {
            url: path.to_string(),
            details: format!("failed to serialize request body: {e}"),
        })?;
        let resp = self.send(Method::PUT, path, kind, id, Some(value)).await?;
        let url = resp.url().to_string();
        resp.json().await.map_err(|e| ApiError::ResponseParseError {
            url,
            details: e.to_string(),
        })
    }

    /// DELETE `path`, returning `Ok(())` on any success status.
    pub(crate) async fn delete(
        &self,
        path: &str,
        kind: &str,
        id: Option<&str>,
    ) -> Result<(), ApiError> {
        self.send(Method::DELETE, path, kind, id, None).await?;
        Ok(())
    }

    /// Perform a single logical request, retrying transient failures.
    ///
    /// The `kind`/`id` context is only used to build accurate error messages
    /// (e.g. `group 'foo' not found`).
    async fn send(
        &self,
        method: Method,
        path: &str,
        kind: &str,
        id: Option<&str>,
        body: Option<serde_json::Value>,
    ) -> Result<reqwest::Response, ApiError> {
        let url = format!("{}{path}", self.base_url);
        let mut attempt = 0u32;

        loop {
            attempt += 1;

            let resp = match self.send_once(method.clone(), &url, &body).await {
                Ok(resp) => resp,
                Err(e) => {
                    if attempt >= MAX_ATTEMPTS {
                        return Err(e);
                    }
                    self.delay(attempt, None).await;
                    continue;
                }
            };

            let status = resp.status();
            if status.is_success() {
                return Ok(resp);
            }

            let retry_after = retry_after_secs(&resp);
            let retryable = status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error();
            if retryable && attempt < MAX_ATTEMPTS {
                self.delay(attempt, retry_after).await;
                continue;
            }

            return Err(normalize_error(&method, &url, kind, id, status, retry_after, resp).await);
        }
    }

    /// Issue one HTTP request with the NetBird auth scheme applied.
    async fn send_once(
        &self,
        method: Method,
        url: &str,
        body: &Option<serde_json::Value>,
    ) -> Result<reqwest::Response, ApiError> {
        let mut req = self
            .http
            .request(method, url)
            .header("Authorization", format!("Token {}", self.token));

        if let Some(value) = body {
            req = req.json(value);
        }

        req.send().await.map_err(|e| {
            if e.is_timeout() {
                ApiError::Timeout {
                    url: url.to_string(),
                    duration_secs: DEFAULT_TIMEOUT_SECS,
                }
            } else {
                ApiError::ConnectionFailed {
                    url: url.to_string(),
                    source: e,
                }
            }
        })
    }

    /// Sleep before the next retry attempt, with capped exponential backoff.
    async fn delay(&self, attempt: u32, retry_after: Option<u64>) {
        let backoff_ms = BASE_BACKOFF_MS * (1u64 << (attempt - 1));
        let backoff = Duration::from_millis(backoff_ms.min(MAX_BACKOFF_MS));
        let delay = retry_after
            .map(Duration::from_secs)
            .unwrap_or(backoff)
            .min(Duration::from_millis(MAX_BACKOFF_MS));
        tokio::time::sleep(delay).await;
    }
}

fn retry_after_secs(resp: &reqwest::Response) -> Option<u64> {
    resp.headers()
        .get("retry-after")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.trim().parse().ok())
}

/// Convert a non-success, non-retryable status into a typed `ApiError`.
async fn normalize_error(
    method: &Method,
    url: &str,
    kind: &str,
    id: Option<&str>,
    status: StatusCode,
    retry_after: Option<u64>,
    resp: reqwest::Response,
) -> ApiError {
    match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
            let detail = resp.text().await.unwrap_or_default();
            ApiError::AuthFailed {
                url: url.to_string(),
                status: status.as_u16(),
                detail,
            }
        }
        StatusCode::NOT_FOUND => ApiError::NotFound {
            resource_kind: kind.to_string(),
            resource_id: id.unwrap_or_default().to_string(),
        },
        StatusCode::TOO_MANY_REQUESTS => {
            let _body = resp.text().await;
            ApiError::RateLimited {
                url: url.to_string(),
                retry_after_secs: retry_after,
                attempts: MAX_ATTEMPTS,
            }
        }
        _ => {
            let body = resp.text().await.unwrap_or_default();
            ApiError::HttpError {
                method: method.to_string(),
                url: url.to_string(),
                status: status.as_u16(),
                body,
            }
        }
    }
}
