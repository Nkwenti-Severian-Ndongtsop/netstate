use std::fmt;

use crate::api::errors::ApiError;
use crate::config::errors::ConfigError;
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

impl From<std::io::Error> for NetstateError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::error::Error;

    #[test]
    fn config_error_display_contains_help() {
        let err = NetstateError::Config(ConfigError::FileNotFound {
            path: "test.yaml".to_string(),
        });
        let msg = err.to_string();
        assert!(msg.contains("not found"));
        assert!(msg.contains("help:"));
    }

    #[test]
    fn resource_error_display_contains_help() {
        let err = NetstateError::Resource(ResourceError::InvalidName {
            resource: "group".to_string(),
            name: "bad name".to_string(),
            reason: "has spaces".to_string(),
        });
        let msg = err.to_string();
        assert!(msg.contains("invalid"));
        assert!(msg.contains("help:"));
    }

    #[test]
    fn internal_error_display_mentions_bug_report() {
        let err = NetstateError::Internal("something broke".to_string());
        let msg = err.to_string();
        assert!(msg.contains("internal error"));
        assert!(msg.contains("bug in netstate"));
        assert!(msg.contains("https://"));
    }

    #[test]
    fn io_error_display_contains_help() {
        let io_err = std::io::Error::new(std::io::ErrorKind::NotFound, "file missing");
        let err = NetstateError::Io(io_err);
        let msg = err.to_string();
        assert!(msg.contains("I/O error"));
        assert!(msg.contains("help:"));
    }

    #[test]
    fn from_config_error() {
        let err: NetstateError = ConfigError::InvalidPath {
            path: "/bad".to_string(),
        }
        .into();
        assert!(matches!(err, NetstateError::Config(_)));
    }

    #[test]
    fn from_resource_error() {
        let err: NetstateError = ResourceError::DuplicateName {
            resource: "group".to_string(),
            name: "dup".to_string(),
        }
        .into();
        assert!(matches!(err, NetstateError::Resource(_)));
    }

    #[test]
    fn from_io_error() {
        let io_err = std::io::Error::other("oops");
        let err: NetstateError = io_err.into();
        assert!(matches!(err, NetstateError::Io(_)));
    }

    #[test]
    fn source_returns_some_for_wrapped_errors() {
        let err = NetstateError::Config(ConfigError::InvalidPath {
            path: "/".to_string(),
        });
        assert!(err.source().is_some());
    }

    #[test]
    fn source_returns_none_for_internal() {
        let err = NetstateError::Internal("test".to_string());
        assert!(err.source().is_none());
    }

    #[test]
    fn unreconcilable_display_is_not_a_bug() {
        let err = NetstateError::Unreconcilable("peer 'x' is not in NetBird".into());
        let msg = err.to_string();
        assert!(msg.contains("cannot reconcile"));
        assert!(!msg.contains("internal error"));
        assert!(!msg.contains("bug"));
    }
}
