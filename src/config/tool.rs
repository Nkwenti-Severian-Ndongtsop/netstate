use serde::Deserialize;
use std::path::Path;

use crate::config::errors::ConfigError;

/// Tool configuration: runtime settings for the netstate binary.
///
/// Loaded from `netstate.config.json` (or a custom path). Controls
/// which resources are managed, how manual changes are handled, and
/// the NetBird API endpoint.
#[derive(Debug, Deserialize, Clone)]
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

impl Default for ToolConfig {
    fn default() -> Self {
        Self {
            manual_changes: ManualChangesConfig::default(),
            resources: Vec::new(),
            netbird: NetbirdConfig::default(),
        }
    }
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
