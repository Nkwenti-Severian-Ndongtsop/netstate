use std::time::Duration;

use reqwest::{Method, StatusCode};
use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::api::client::NetBirdClient;
use crate::api::errors::ApiError;

/// Per-request timeout applied to every API call.
const DEFAULT_TIMEOUT_SECS: u64 = 30;
/// Maximum number of attempts for a single logical request (original + retries).
const MAX_ATTEMPTS: u32 = 3;
/// Base backoff between retries, doubling per attempt (200ms, 400ms, ...).
const BASE_BACKOFF_MS: u64 = 200;
/// Upper bound on how long we are willing to sleep between retries.
const MAX_BACKOFF_MS: u64 = 5000;

impl NetBirdClient {
    /// GET `path` and deserialize the JSON body into `T`.
    pub(crate) async fn get_json<T: DeserializeOwned>(
        &self,
        path: &str,
        kind: &str,
        id: Option<&str>,
    ) -> Result<T, ApiError> {
        let resp = self.send(Method::GET, path, kind, id, None).await?;
        let url = resp.url().to_string();
        decode_body(resp, &url).await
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
        decode_body(resp, &url).await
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
        decode_body(resp, &url).await
    }

    /// DELETE `path`, returning `Ok(())` on any success status.
    ///
    /// Deleting an already-absent resource is treated as success (idempotent):
    /// the NetBird API reports a delete of a nonexistent resource as a 400
    /// with a "not found" message (and sometimes 404), which for a delete is
    /// the same end state as a successful one.
    pub(crate) async fn delete(
        &self,
        path: &str,
        kind: &str,
        id: Option<&str>,
    ) -> Result<(), ApiError> {
        match self.send(Method::DELETE, path, kind, id, None).await {
            Ok(_) => Ok(()),
            Err(ApiError::NotFound { .. }) => Ok(()),
            Err(ApiError::HttpError {
                status: 400,
                message,
                ..
            }) if message.to_lowercase().contains("not found") => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// Perform a single logical request, retrying transient failures.
    ///
    /// The `kind`/`id` context is only used to build accurate error messages
    /// (e.g. `group 'foo' not found`).
    pub(crate) async fn send(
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
            tracing::debug!(
                method = %method,
                url = %url,
                status = status.as_u16(),
                "API response"
            );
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
        tracing::debug!(method = %method, url = %url, "API request");
        if let Some(value) = body {
            tracing::trace!(body = %value, "API request body");
        }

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

/// Read the response body and deserialize it, including a body preview in the
/// error so API format mismatches are diagnosable.
async fn decode_body<T: DeserializeOwned>(
    resp: reqwest::Response,
    url: &str,
) -> Result<T, ApiError> {
    let bytes = resp.bytes().await.map_err(|e| ApiError::ConnectionFailed {
        url: url.to_string(),
        source: e,
    })?;
    tracing::trace!(
        url = %url,
        body = %String::from_utf8_lossy(&bytes[..bytes.len().min(500)]),
        "API response body"
    );
    match serde_json::from_slice::<T>(&bytes) {
        Ok(value) => Ok(value),
        Err(e) => {
            let preview = String::from_utf8_lossy(&bytes[..bytes.len().min(200)]).to_string();
            Err(ApiError::ResponseParseError {
                url: url.to_string(),
                details: format!("{e}; body: {preview}"),
            })
        }
    }
}

/// The JSON error body the NetBird API returns for non-success responses,
/// e.g. `{"message": "group name shouldn't be empty", "code": 422}`. Only the
/// `message` is used; the `code` field (which mirrors the HTTP status) is
/// ignored.
#[derive(serde::Deserialize)]
struct ApiErrorBody {
    #[serde(default)]
    message: Option<String>,
}

/// Read the response body and extract the API's human-readable `message`,
/// falling back to the raw body text when it is not JSON or has no message.
async fn error_message(resp: reqwest::Response) -> String {
    let text = resp.text().await.unwrap_or_default();
    serde_json::from_str::<ApiErrorBody>(&text)
        .ok()
        .and_then(|b| b.message)
        .filter(|m| !m.is_empty())
        .unwrap_or(text)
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
    let message = error_message(resp).await;
    tracing::warn!(
        method = %method,
        url = %url,
        status = status.as_u16(),
        message = %message,
        "API error"
    );
    match status {
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => ApiError::AuthFailed {
            url: url.to_string(),
            status: status.as_u16(),
            message,
        },
        StatusCode::NOT_FOUND => ApiError::NotFound {
            resource_kind: kind.to_string(),
            resource_id: id.unwrap_or_default().to_string(),
            message,
        },
        StatusCode::CONFLICT => ApiError::Conflict {
            url: url.to_string(),
            status: status.as_u16(),
            message,
        },
        StatusCode::UNPROCESSABLE_ENTITY => ApiError::Validation {
            url: url.to_string(),
            status: status.as_u16(),
            message,
        },
        StatusCode::TOO_MANY_REQUESTS => ApiError::RateLimited {
            url: url.to_string(),
            retry_after_secs: retry_after,
            attempts: MAX_ATTEMPTS,
        },
        _ => ApiError::HttpError {
            method: method.to_string(),
            url: url.to_string(),
            status: status.as_u16(),
            message,
        },
    }
}
