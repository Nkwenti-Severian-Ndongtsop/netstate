use std::fmt;

use crate::api::errors::ApiError;
use crate::config::errors::ConfigError;
use crate::notify::NotifyError;
use crate::resources::errors::ResourceError;

/// Top-level error type for the netstate tool.
///
/// Composes all sub-module errors into a single type. Each variant
/// wraps the specific module's error, preserving full context while
/// keeping the call site clean with `?` operator usage.
#[derive(Debug)]
pub enum NetstateError {
    /// Configuration loading or parsing failed.
    Config(ConfigError),

    /// Resource validation failed.
    Resource(ResourceError),

    /// A NetBird API call failed.
    Api(ApiError),

    /// An out-of-band notification (e.g. a Discord webhook) failed to send.
    Notify(NotifyError),

    /// A general I/O error (file system, stdin, etc.).
    Io(std::io::Error),

    /// An internal bug or unexpected condition.
    Internal(String),

    /// The live org cannot be reconciled to the declared state (e.g. a
    /// declared peer does not exist in NetBird). Fixing the declaration or
    /// the live org solves it; this is not a bug.
    Unreconcilable(String),
}

impl fmt::Display for NetstateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Config(e) => write!(f, "{e}"),
            Self::Resource(e) => write!(f, "{e}"),
            Self::Api(e) => write!(f, "{e}"),
            Self::Notify(e) => write!(f, "{e}"),
            Self::Io(e) => write!(
                f,
                "I/O error: {e}\n  \
                 help: check file permissions and disk space."
            ),
            Self::Internal(msg) => write!(
                f,
                "internal error: {msg}\n  \
                 this is a bug in netstate. Please report it at \
                 https://github.com/anomalyco/netstate/issues"
            ),
            Self::Unreconcilable(reason) => write!(
                f,
                "cannot reconcile: {reason}\n  \
                 align the declaration or fix the live org and re-run."
            ),
        }
    }
}

impl std::error::Error for NetstateError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Config(e) => Some(e),
            Self::Resource(e) => Some(e),
            Self::Api(e) => Some(e),
            Self::Notify(e) => Some(e),
            Self::Io(e) => Some(e),
            Self::Internal(_) => None,
            Self::Unreconcilable(_) => None,
        }
    }
}

impl From<ConfigError> for NetstateError {
    fn from(e: ConfigError) -> Self {
        Self::Config(e)
    }
}

impl From<ResourceError> for NetstateError {
    fn from(e: ResourceError) -> Self {
        Self::Resource(e)
    }
}

impl From<ApiError> for NetstateError {
    fn from(e: ApiError) -> Self {
        Self::Api(e)
    }
}

impl From<NotifyError> for NetstateError {
    fn from(e: NotifyError) -> Self {
        Self::Notify(e)
    }
}

impl From<std::io::Error> for NetstateError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}
