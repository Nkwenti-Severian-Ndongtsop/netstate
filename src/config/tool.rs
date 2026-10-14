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

    /// Out-of-band notifications (currently Discord webhooks).
    #[serde(default)]
    pub notifications: NotificationsConfig,
}

impl ToolConfig {
    /// Resolve the Discord webhook URL: the `NETSTATE_DISCORD_WEBHOOK` env
    /// var first (preferred — never commit the URL), then the
    /// `notifications.discord.webhookUrl` config value. Returns `None` when
    /// neither is set, which disables Discord notifications entirely.
    pub fn discord_webhook_url(&self) -> Option<String> {
        match std::env::var("NETSTATE_DISCORD_WEBHOOK") {
            Ok(v) if !v.trim().is_empty() => Some(v),
            _ => self
                .notifications
                .discord
                .as_ref()
                .and_then(|d| d.webhook_url.clone()),
        }
    }

    /// How `review`/`apply`/`plan` should treat changes made outside the
    /// declared config file.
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

/// The two ways `apply` can treat manual changes detected outside the
/// declared config file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManualChangeMode {
    /// Stage a `pending` decision for explicit human review.
    Review,
    /// Auto-revert to the declared state without staging.
    Reject,
}

#[derive(Debug, Deserialize, Clone)]
pub struct ManualChangesConfig {
    /// How to handle changes detected outside the declared config file.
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

/// Out-of-band notification channels.
#[derive(Debug, Deserialize, Clone, Default)]
pub struct NotificationsConfig {
    /// Discord webhook notifications for newly-staged pending manual changes.
    #[serde(default)]
    pub discord: Option<DiscordConfig>,
}

#[derive(Debug, Deserialize, Clone)]
pub struct DiscordConfig {
    /// Discord webhook URL for pending-change notifications.
    ///
    /// Prefer the `NETSTATE_DISCORD_WEBHOOK` env var over committing this
    /// value — the URL is a bearer secret.
    #[serde(default, rename = "webhookUrl")]
    pub webhook_url: Option<String>,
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
