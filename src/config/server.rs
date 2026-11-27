use std::path::Path;

use crate::config::errors::ConfigError;
use crate::resources::dns_settings::DnsSettings;
use crate::resources::group::Group;
use crate::resources::nameserver_group::NameserverGroup;
use crate::resources::network::Network;
use crate::resources::peer::Peer;
use crate::resources::policy::Policy;
use crate::resources::posture_check::PostureCheck;
use crate::resources::setup_key::SetupKey;

/// Server configuration: the declared state of NetBird resources.
///
/// Loaded from YAML files — either a single file or a directory of files.
/// Each file may contain one or more resource definitions.
#[derive(Debug, Clone, Default, serde::Deserialize)]
pub struct ServerConfig {
    #[serde(default)]
    pub groups: Vec<Group>,
    #[serde(default)]
    pub peers: Vec<Peer>,
    #[serde(default)]
    pub policies: Vec<Policy>,
    #[serde(default)]
    pub posture_checks: Vec<PostureCheck>,
    #[serde(default)]
    pub networks: Vec<Network>,
    #[serde(default)]
    pub nameserver_groups: Vec<NameserverGroup>,
    /// Account-level DNS settings singleton.
    #[serde(default)]
    pub dns_settings: Option<DnsSettings>,
    #[serde(default)]
    pub setup_keys: Vec<SetupKey>,
}

/// Load server configuration from a path (file or directory).
///
/// If the path is a directory, all `.yaml` / `.yml` files are loaded
/// and their group definitions merged. Returns an error if any file
/// is unreadable or unparseable.
pub fn load(path: &Path) -> Result<ServerConfig, ConfigError> {
    if path.is_dir() {
        load_dir(path)
    } else if path.is_file() {
        load_file(path)
    } else {
        Err(ConfigError::InvalidPath {
            path: path.display().to_string(),
        })
    }
}

fn load_dir(dir: &Path) -> Result<ServerConfig, ConfigError> {
    let mut groups = Vec::new();
    let mut peers = Vec::new();
    let mut policies = Vec::new();
    let mut posture_checks = Vec::new();
    let mut networks = Vec::new();
    let mut nameserver_groups = Vec::new();
    let mut dns_settings: Option<DnsSettings> = None;
    let mut setup_keys = Vec::new();

    let entries = std::fs::read_dir(dir).map_err(|e| ConfigError::FileUnreadable {
        path: dir.display().to_string(),
        source: e,
    })?;

    for entry in entries {
        let entry = entry.map_err(|e| ConfigError::FileUnreadable {
            path: dir.display().to_string(),
            source: e,
        })?;

        let path = entry.path();
        let is_yaml = path
            .extension()
            .map(|e| e == "yaml" || e == "yml")
            .unwrap_or(false);

        if is_yaml {
            let cfg = load_file(&path)?;
            groups.extend(cfg.groups);
            peers.extend(cfg.peers);
            policies.extend(cfg.policies);
            posture_checks.extend(cfg.posture_checks);
            networks.extend(cfg.networks);
            nameserver_groups.extend(cfg.nameserver_groups);
            if cfg.dns_settings.is_some() {
                if dns_settings.is_some() {
                    return Err(ConfigError::ParseError {
                        path: path.display().to_string(),
                        details: "dns_settings is a singleton and may only be declared once"
                            .to_string(),
                    });
                }
                dns_settings = cfg.dns_settings;
            }
            setup_keys.extend(cfg.setup_keys);
        }
    }

    Ok(ServerConfig {
        groups,
        peers,
        policies,
        posture_checks,
        networks,
        nameserver_groups,
        dns_settings,
        setup_keys,
    })
}

fn load_file(path: &Path) -> Result<ServerConfig, ConfigError> {
    let content = std::fs::read_to_string(path).map_err(|e| ConfigError::FileUnreadable {
        path: path.display().to_string(),
        source: e,
    })?;

    let mut cfg: ServerConfig =
        serde_yaml::from_str(&content).map_err(|e| ConfigError::ParseError {
            path: path.display().to_string(),
            details: e.to_string(),
        })?;

    // Stamp the path on any resources that came from this file, for error reporting.
    for group in &mut cfg.groups {
        group.source_file = Some(path.display().to_string());
    }
    for peer in &mut cfg.peers {
        peer.source_file = Some(path.display().to_string());
    }
    for policy in &mut cfg.policies {
        policy.source_file = Some(path.display().to_string());
    }
    for posture_check in &mut cfg.posture_checks {
        posture_check.source_file = Some(path.display().to_string());
    }
    for network in &mut cfg.networks {
        network.source_file = Some(path.display().to_string());
    }
    for nameserver_group in &mut cfg.nameserver_groups {
        nameserver_group.source_file = Some(path.display().to_string());
    }
    if let Some(dns_settings) = &mut cfg.dns_settings {
        dns_settings.source_file = Some(path.display().to_string());
    }
    for setup_key in &mut cfg.setup_keys {
        setup_key.source_file = Some(path.display().to_string());
    }

    Ok(cfg)
}
