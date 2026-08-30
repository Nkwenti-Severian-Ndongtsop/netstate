use std::path::Path;

use crate::config::errors::ConfigError;
use crate::resources::group::Group;

/// Server configuration: the declared state of NetBird resources.
///
/// Loaded from YAML files — either a single file or a directory of files.
/// Each file may contain one or more resource definitions.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct ServerConfig {
    #[serde(default)]
    pub groups: Vec<Group>,
    // TODO: peers, policies (v0.3, v0.4)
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
        }
    }

    Ok(ServerConfig { groups })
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

    // Stamp the path on any groups that came from this file, for error reporting.
    for group in &mut cfg.groups {
        group.source_file = Some(path.display().to_string());
    }

    Ok(cfg)
}
