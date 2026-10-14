use netstate::config::errors::ConfigError;
use netstate::config::tool::{load, NetbirdConfig, ToolConfig};
use std::fs;
use std::path::Path;
use std::sync::{Mutex, OnceLock};
use tempfile::TempDir;

/// Serializes tests that read/mutate the `NETSTATE_DISCORD_WEBHOOK` env var.
/// Rust runs tests in parallel threads, and env vars are process-global, so
/// without this lock one test's `set_var` can race another's `var` read.
fn discord_env_lock() -> &'static Mutex<()> {
    static LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    LOCK.get_or_init(|| Mutex::new(()))
}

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

#[test]
fn load_parses_notifications_discord_webhook() {
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("netstate.config.json");
    fs::write(
        &path,
        r#"{"notifications":{"discord":{"webhookUrl":"https://discord.com/api/webhooks/abc/def"}}}"#,
    )
    .unwrap();

    let cfg = load(&path).unwrap();
    assert_eq!(
        cfg.notifications
            .discord
            .as_ref()
            .and_then(|d| d.webhook_url.as_deref()),
        Some("https://discord.com/api/webhooks/abc/def")
    );
}

#[test]
fn default_config_has_no_notifications() {
    let _guard = discord_env_lock().lock().unwrap();
    let cfg = ToolConfig::default();
    assert!(cfg.notifications.discord.is_none());
    assert_eq!(cfg.discord_webhook_url(), None);
}

#[test]
fn discord_webhook_url_from_config() {
    let _guard = discord_env_lock().lock().unwrap();
    std::env::remove_var("NETSTATE_DISCORD_WEBHOOK");
    let cfg = ToolConfig {
        notifications: netstate::config::tool::NotificationsConfig {
            discord: Some(netstate::config::tool::DiscordConfig {
                webhook_url: Some("https://discord.com/api/webhooks/cfg".to_string()),
            }),
        },
        ..ToolConfig::default()
    };
    assert_eq!(
        cfg.discord_webhook_url().as_deref(),
        Some("https://discord.com/api/webhooks/cfg")
    );
}

#[test]
fn discord_webhook_env_overrides_config_and_works_alone() {
    let _guard = discord_env_lock().lock().unwrap();
    // Env var beats the config value.
    std::env::set_var(
        "NETSTATE_DISCORD_WEBHOOK",
        "https://discord.com/api/webhooks/env",
    );
    let cfg = ToolConfig {
        notifications: netstate::config::tool::NotificationsConfig {
            discord: Some(netstate::config::tool::DiscordConfig {
                webhook_url: Some("https://discord.com/api/webhooks/cfg".to_string()),
            }),
        },
        ..ToolConfig::default()
    };
    assert_eq!(
        cfg.discord_webhook_url().as_deref(),
        Some("https://discord.com/api/webhooks/env")
    );

    // Env var alone (no config block) is enough.
    let bare = ToolConfig::default();
    assert_eq!(
        bare.discord_webhook_url().as_deref(),
        Some("https://discord.com/api/webhooks/env")
    );

    std::env::remove_var("NETSTATE_DISCORD_WEBHOOK");
    assert_eq!(bare.discord_webhook_url(), None);
}

#[test]
fn discord_webhook_ignores_blank_env() {
    let _guard = discord_env_lock().lock().unwrap();
    std::env::set_var("NETSTATE_DISCORD_WEBHOOK", "   ");
    let cfg = ToolConfig {
        notifications: netstate::config::tool::NotificationsConfig {
            discord: Some(netstate::config::tool::DiscordConfig {
                webhook_url: Some("https://discord.com/api/webhooks/cfg".to_string()),
            }),
        },
        ..ToolConfig::default()
    };
    assert_eq!(
        cfg.discord_webhook_url().as_deref(),
        Some("https://discord.com/api/webhooks/cfg"),
        "blank env var must fall through to the configured value"
    );
    std::env::remove_var("NETSTATE_DISCORD_WEBHOOK");
}
