use serde::Deserialize;
use std::path::Path;

use crate::config::errors::ConfigError;

/// Default NetBird management API base URL (hosted cloud).
pub const DEFAULT_MANAGEMENT_URL: &str = "https://api.netbird.io";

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

    /// Path to the state ledger file. Defaults to `state.json`.
    #[serde(default, rename = "stateFile")]
    pub state_file: Option<String>,

    #[serde(default)]
    pub netbird: NetbirdConfig,
}

impl ToolConfig {
    /// How `review`/`apply`/`plan` should treat changes made outside of git.
    pub fn manual_change_mode(&self) -> ManualChangeMode {
        if self.manual_changes.mode == "reject" {
            ManualChangeMode::Reject
        } else {
            ManualChangeMode::Review
        }
    }

    /// Path to the state ledger file, defaulting to `state.json`.
    pub fn state_file_path(&self) -> String {
        self.state_file
            .clone()
            .unwrap_or_else(|| "state.json".to_string())
    }
}

/// The two ways `apply` can treat manual changes detected outside of git.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManualChangeMode {
    /// Stage a `pending` decision for explicit human review.
    Review,
    /// Auto-revert to the declared state without staging.
    Reject,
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

impl NetbirdConfig {
    /// Resolved management API base URL, defaulting to the hosted API.
    pub fn base_url(&self) -> String {
        self.management_url
            .clone()
            .unwrap_or_else(|| DEFAULT_MANAGEMENT_URL.to_string())
    }

    /// Resolve the API token: `NETBIRD_API_TOKEN` env var first, then the
    /// `apiToken` field from the tool config.
    pub fn resolve_token(&self) -> Option<String> {
        std::env::var("NETBIRD_API_TOKEN")
            .ok()
            .or_else(|| self.api_token.clone())
    }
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

    if config.manual_changes.mode != "review" && config.manual_changes.mode != "reject" {
        return Err(ConfigError::InvalidField {
            path: path.display().to_string(),
            field: "manualChanges.mode".to_string(),
            reason: format!(
                "expected \"review\" or \"reject\", got \"{}\"",
                config.manual_changes.mode
            ),
        });
    }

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

    #[test]
    fn load_invalid_mode_returns_error() {
        let dir = TempDir::new().unwrap();
        let path = dir.path().join("bad-mode.json");
        fs::write(&path, r#"{"manualChanges":{"mode":"auto-destroy"}}"#).unwrap();

        let err = load(&path).unwrap_err();
        assert!(matches!(err, ConfigError::InvalidField { .. }));
    }

    #[test]
    fn base_url_defaults_to_hosted_api() {
        let cfg = NetbirdConfig::default();
        assert_eq!(cfg.base_url(), "https://api.netbird.io");
    }

    #[test]
    fn base_url_uses_configured_url() {
        let cfg = NetbirdConfig {
            management_url: Some("https://mgr.example.com".to_string()),
            api_token: None,
        };
        assert_eq!(cfg.base_url(), "https://mgr.example.com");
    }

    #[test]
    fn resolve_token_prefers_env_over_config_and_falls_back() {
        let cfg = NetbirdConfig {
            management_url: None,
            api_token: Some("config-token".to_string()),
        };

        std::env::remove_var("NETBIRD_API_TOKEN");
        assert_eq!(cfg.resolve_token().as_deref(), Some("config-token"));

        std::env::set_var("NETBIRD_API_TOKEN", "env-token");
        let resolved = cfg.resolve_token();
        std::env::remove_var("NETBIRD_API_TOKEN");

        assert_eq!(resolved.as_deref(), Some("env-token"));
    }
}
