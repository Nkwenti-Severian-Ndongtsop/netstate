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
