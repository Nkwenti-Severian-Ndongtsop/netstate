use serde::Deserialize;
use std::path::Path;

use crate::config::errors::ConfigError;

/// Tool configuration: runtime settings for the netstate binary.
///
/// Loaded from `netstate.config.json` (or a custom path). Controls
/// which resources are managed, how manual changes are handled, and
/// the NetBird API endpoint.
#[derive(Debug, Deserialize, Clone, Default)]
pub struct ToolConfig {
    #[serde(default, rename = "manualChanges")]
    pub manual_changes: ManualChangesConfig,

    /// Resource kinds to manage. Empty means nothing is managed (opt-in).
    /// Example: `["group", "peer", "policy"]`
    #[serde(default)]
    pub resources: Vec<String>,

    #[serde(default)]
    #[allow(dead_code)]
    pub netbird: NetbirdConfig,
}

#[derive(Debug, Deserialize, Clone)]
pub struct ManualChangesConfig {
    /// How to handle changes detected outside of git.
    /// `"review"` — stage for human decision (default).
    /// `"reject"` — auto-revert to declared state.
    #[serde(default = "default_mode")]
    pub mode: String,
}

impl Default for ManualChangesConfig {
    fn default() -> Self {
        Self {
            mode: default_mode(),
        }
    }
}

#[derive(Debug, Deserialize, Clone, Default)]
pub struct NetbirdConfig {
    /// The NetBird management API URL.
    #[serde(default, rename = "managementUrl")]
    pub management_url: Option<String>,

    /// API token. Prefer the `NETBIRD_API_TOKEN` env var over this.
    #[serde(default, rename = "apiToken")]
    pub api_token: Option<String>,
}

fn default_mode() -> String {
    "review".to_string()
}

/// Load tool configuration from the given JSON path.
///
/// Falls back to defaults if the file is missing or malformed — a
/// fresh checkout with zero config should still run and print a banner.
pub fn load(path: &Path) -> Result<ToolConfig, ConfigError> {
    let content = match std::fs::read_to_string(path) {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            tracing::debug!(
                "tool config not found at {}, using defaults",
                path.display()
            );
            return Ok(ToolConfig::default());
        }
        Err(e) => {
            return Err(ConfigError::FileUnreadable {
                path: path.display().to_string(),
                source: e,
            });
        }
    };

    let config: ToolConfig =
        serde_json::from_str(&content).map_err(|e| ConfigError::ParseError {
            path: path.display().to_string(),
            details: e.to_string(),
        })?;

    tracing::debug!(?config, "loaded tool config");
    Ok(config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    #[test]
    fn default_config() {
        let cfg = ToolConfig::default();
        assert_eq!(cfg.manual_changes.mode, "review");
        assert!(cfg.resources.is_empty());
        assert!(cfg.netbird.management_url.is_none());
        assert!(cfg.netbird.api_token.is_none());
    }

    #[test]
    fn load_valid_config() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("netstate.config.json");
        fs::write(
            &path,
            r#"{"manualChanges":{"mode":"reject"},"resources":["group","peer"],"netbird":{"managementUrl":"https://api.netbird.io"}}"#,
        ).unwrap();

        let cfg = load(&path).unwrap();
        assert_eq!(cfg.manual_changes.mode, "reject");
        assert_eq!(cfg.resources, vec!["group", "peer"]);
        assert_eq!(
            cfg.netbird.management_url,
            Some("https://api.netbird.io".to_string())
        );
    }

    #[test]
    fn load_missing_file_returns_defaults() {
        let cfg = load(Path::new("/nonexistent/config.json")).unwrap();
        assert_eq!(cfg.manual_changes.mode, "review");
        assert!(cfg.resources.is_empty());
    }

    #[test]
    fn load_invalid_json_returns_parse_error() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("bad.json");
        fs::write(&path, "{ invalid json }").unwrap();

        let err = load(&path).unwrap_err();
        assert!(matches!(err, ConfigError::ParseError { .. }));
    }

    #[test]
    fn load_partial_config_uses_defaults() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("partial.json");
        fs::write(&path, r#"{"resources":["group"]}"#).unwrap();

        let cfg = load(&path).unwrap();
        assert_eq!(cfg.manual_changes.mode, "review");
        assert_eq!(cfg.resources, vec!["group"]);
        assert!(cfg.netbird.management_url.is_none());
    }
}
