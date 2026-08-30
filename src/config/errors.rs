use std::fmt;

/// Configuration-related errors.
///
/// These cover failures during YAML/JSON parsing, missing files,
/// and invalid field values in config files.
#[allow(dead_code)]
#[derive(Debug)]
pub enum ConfigError {
    /// The config file could not be found at the specified path.
    FileNotFound { path: String },

    /// The file exists but could not be read (permissions, I/O error).
    FileUnreadable {
        path: String,
        source: std::io::Error,
    },

    /// The file content could not be parsed (YAML or JSON syntax error).
    ParseError { path: String, details: String },

    /// A required field is missing or has an invalid value.
    InvalidField {
        path: String,
        field: String,
        reason: String,
    },

    /// The config path exists but is neither a file nor a directory.
    InvalidPath { path: String },
}

impl fmt::Display for ConfigError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::FileNotFound { path } => write!(
                f,
                "config file not found: {path}\n  \
                 help: ensure the file exists and the path is correct. \
                 Use 'netstate validate <path>' to check your config."
            ),
            Self::FileUnreadable { path, source } => write!(
                f,
                "cannot read config file: {path}\n  \
                 reason: {source}\n  \
                 help: check file permissions or whether the path is a directory."
            ),
            Self::ParseError { path, details } => write!(
                f,
                "failed to parse config file: {path}\n  \
                 details: {details}\n  \
                 help: verify the file is valid YAML (server config) or JSON (tool config) \
                 and that all required fields are present."
            ),
            Self::InvalidField {
                path,
                field,
                reason,
            } => write!(
                f,
                "invalid field in config: {path}\n  \
                 field: {field}\n  \
                 reason: {reason}\n  \
                 help: check the config schema reference for accepted values."
            ),
            Self::InvalidPath { path } => write!(
                f,
                "path is neither a file nor a directory: {path}\n  \
                 help: provide a path to a .yaml/.yml file or a directory containing them."
            ),
        }
    }
}

impl std::error::Error for ConfigError {}

impl From<serde_yaml::Error> for ConfigError {
    fn from(err: serde_yaml::Error) -> Self {
        Self::ParseError {
            path: String::new(), // filled by caller
            details: err.to_string(),
        }
    }
}

impl From<serde_json::Error> for ConfigError {
    fn from(err: serde_json::Error) -> Self {
        Self::ParseError {
            path: String::new(),
            details: err.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_not_found_display() {
        let err = ConfigError::FileNotFound {
            path: "cfg.yaml".to_string(),
        };
        let msg = err.to_string();
        assert!(msg.contains("cfg.yaml"));
        assert!(msg.contains("not found"));
        assert!(msg.contains("help:"));
    }

    #[test]
    fn file_unreadable_display() {
        let io_err = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "denied");
        let err = ConfigError::FileUnreadable {
            path: "secret.yaml".to_string(),
            source: io_err,
        };
        let msg = err.to_string();
        assert!(msg.contains("secret.yaml"));
        assert!(msg.contains("cannot read"));
        assert!(msg.contains("help:"));
    }

    #[test]
    fn parse_error_display() {
        let err = ConfigError::ParseError {
            path: "bad.yaml".to_string(),
            details: "unexpected token".to_string(),
        };
        let msg = err.to_string();
        assert!(msg.contains("bad.yaml"));
        assert!(msg.contains("unexpected token"));
        assert!(msg.contains("help:"));
    }

    #[test]
    fn invalid_field_display() {
        let err = ConfigError::InvalidField {
            path: "config.yaml".to_string(),
            field: "mode".to_string(),
            reason: "must be review or reject".to_string(),
        };
        let msg = err.to_string();
        assert!(msg.contains("mode"));
        assert!(msg.contains("must be review or reject"));
        assert!(msg.contains("help:"));
    }

    #[test]
    fn invalid_path_display() {
        let err = ConfigError::InvalidPath {
            path: "/not/real".to_string(),
        };
        let msg = err.to_string();
        assert!(msg.contains("/not/real"));
        assert!(msg.contains("neither a file nor a directory"));
        assert!(msg.contains("help:"));
    }

    #[test]
    fn from_serde_yaml_error() {
        let yaml_err = serde_yaml::from_str::<serde_json::Value>(": invalid").unwrap_err();
        let err = ConfigError::from(yaml_err);
        assert!(matches!(err, ConfigError::ParseError { .. }));
    }

    #[test]
    fn from_serde_json_error() {
        let json_err = serde_json::from_str::<serde_json::Value>("{ bad }").unwrap_err();
        let err = ConfigError::from(json_err);
        assert!(matches!(err, ConfigError::ParseError { .. }));
    }
}
