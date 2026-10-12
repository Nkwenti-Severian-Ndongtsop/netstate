use std::fmt;

/// NetBird API client errors.
///
/// These cover network failures, authentication issues, rate limiting,
/// and unexpected API responses — not resource validation or config problems.
#[derive(Debug)]
pub enum ApiError {
    /// No API token is configured anywhere (env var or config file).
    MissingToken { env: &'static str },

    /// The API endpoint could not be reached (DNS, TLS, connection refused).
    ConnectionFailed { url: String, source: reqwest::Error },

    /// The API returned a non-success HTTP status that does not map to a
    /// more specific variant below.
    HttpError {
        method: String,
        url: String,
        status: u16,
        message: String,
    },

    /// Authentication failed (invalid or expired API token).
    AuthFailed {
        url: String,
        status: u16,
        message: String,
    },

    /// The requested resource was not found on the API.
    NotFound {
        resource_kind: String,
        resource_id: String,
        message: String,
    },

    /// The API rejected the request because it conflicts with existing state
    /// (e.g. a group or policy with the same name already exists).
    Conflict {
        url: String,
        status: u16,
        message: String,
    },

    /// The API rejected the request because the payload failed validation
    /// (HTTP 422). The `message` is the API's own explanation.
    Validation {
        url: String,
        status: u16,
        message: String,
    },

    /// The API is rate-limiting us (429). Retries were exhausted.
    RateLimited {
        url: String,
        retry_after_secs: Option<u64>,
        attempts: u32,
    },

    /// The API response could not be parsed.
    ResponseParseError { url: String, details: String },

    /// A timeout occurred while waiting for the API.
    Timeout { url: String, duration_secs: u64 },
}

impl fmt::Display for ApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingToken { env } => write!(
                f,
                "no NetBird API token configured\n  \
                 help: set the {env} environment variable, or add an \
                 \"apiToken\" field to the netbird section of the tool config."
            ),
            Self::ConnectionFailed { url, source } => write!(
                f,
                "failed to connect to NetBird API at {url}\n  \
                 error: {source}\n  \
                 help: check that the management URL is correct and reachable \
                 from this network. Verify TLS certificates if applicable."
            ),
            Self::HttpError {
                method,
                url,
                status,
                message,
            } => write!(
                f,
                "API request failed: {method} {url}\n  \
                 status: {status}\n  \
                 response: {message}\n  \
                 help: consult the NetBird API documentation for the expected \
                 request format and status codes."
            ),
            Self::AuthFailed {
                url,
                status,
                message,
            } => write!(
                f,
                "authentication failed for {url}\n  \
                 status: {status}\n  \
                 detail: {message}\n  \
                 help: verify your API token is valid and not expired. Set it via \
                 the NETBIRD_API_TOKEN environment variable or in netstate.config.json."
            ),
            Self::NotFound {
                resource_kind,
                resource_id,
                message,
            } => write!(
                f,
                "{resource_kind} '{resource_id}' not found on NetBird API\n  \
                 detail: {message}\n  \
                 help: ensure the resource exists in your NetBird organization. \
                 If it was recently created, it may take a moment to appear."
            ),
            Self::Conflict {
                url,
                status,
                message,
            } => write!(
                f,
                "conflict with existing state at {url}\n  \
                 status: {status}\n  \
                 detail: {message}\n  \
                 help: a resource with the same name already exists in NetBird. \
                 Adopt it with 'netstate review --keep <name>' or rename the \
                 declared resource."
            ),
            Self::Validation {
                url,
                status,
                message,
            } => write!(
                f,
                "NetBird API rejected the request at {url}\n  \
                 status: {status}\n  \
                 detail: {message}\n  \
                 help: the payload failed the API's validation. Check the resource \
                 definition against the config schema reference."
            ),
            Self::RateLimited {
                url,
                retry_after_secs,
                attempts,
            } => write!(
                f,
                "NetBird API rate limit exceeded after {attempts} attempts\n  \
                 url: {url}\n  \
                 retry-after: {retry_after_secs:?}\n  \
                 help: wait before retrying, or slow down the reconcile cadence."
            ),
            Self::ResponseParseError { url, details } => write!(
                f,
                "failed to parse API response from {url}\n  \
                 details: {details}\n  \
                 help: the API may have returned an unexpected format. This could \
                 indicate an API version mismatch."
            ),
            Self::Timeout { url, duration_secs } => write!(
                f,
                "request to {url} timed out after {duration_secs}s\n  \
                 help: the NetBird API may be temporarily unavailable. \
                 Try again in a moment, or increase the timeout."
            ),
        }
    }
}

impl std::error::Error for ApiError {}
