use std::path::Path;

use crate::config::errors::ConfigError;
use crate::resources::group::Group;
use crate::resources::peer::Peer;

/// Server configuration: the declared state of NetBird resources.
///
/// Loaded from YAML files — either a single file or a directory of files.
/// Each file may contain one or more resource definitions.
#[derive(Debug, Clone, serde::Deserialize)]
pub struct ServerConfig {
    #[serde(default)]
    pub groups: Vec<Group>,
    #[serde(default)]
    pub peers: Vec<Peer>,
    // TODO: policies (v0.4)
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
        }
    }

    Ok(ServerConfig { groups, peers })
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

    Ok(cfg)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn write_yaml(dir: &Path, name: &str, content: &str) {
        fs::write(dir.join(name), content).unwrap();
    }

    #[test]
    fn load_single_file() {
        let dir = TempDir::new().unwrap();
        let yaml =
            "groups:\n  - name: prod\n    description: Production\n    peers:\n      - web-01\n";
        write_yaml(dir.path(), "config.yaml", yaml);

        let cfg = load(&dir.path().join("config.yaml")).unwrap();
        assert_eq!(cfg.groups.len(), 1);
        assert_eq!(cfg.groups[0].name, "prod");
        assert_eq!(cfg.groups[0].peers, vec!["web-01"]);
        assert!(cfg.groups[0].source_file.is_some());
    }

    #[test]
    fn load_single_file_with_peers() {
        let dir = TempDir::new().unwrap();
        let yaml = "groups:\n  - name: prod\n    peers:\n      - web-01\npeers:\n  - name: web-01\n    description: Web tier\n";
        write_yaml(dir.path(), "config.yaml", yaml);

        let cfg = load(&dir.path().join("config.yaml")).unwrap();
        assert_eq!(cfg.groups.len(), 1);
        assert_eq!(cfg.groups[0].peers, vec!["web-01"]);
        assert_eq!(cfg.peers.len(), 1);
        assert_eq!(cfg.peers[0].name, "web-01");
        assert_eq!(cfg.peers[0].description, "Web tier");
        assert!(cfg.peers[0].source_file.is_some());
    }

    #[test]
    fn load_directory_merges_peers() {
        let dir = TempDir::new().unwrap();
        write_yaml(dir.path(), "a.yaml", "peers:\n  - name: web-01\n");
        write_yaml(dir.path(), "b.yaml", "peers:\n  - name: db-01\n");

        let cfg = load(dir.path()).unwrap();
        assert_eq!(cfg.peers.len(), 2);
        let names: Vec<&str> = cfg.peers.iter().map(|p| p.name.as_str()).collect();
        assert!(names.contains(&"web-01"));
        assert!(names.contains(&"db-01"));
    }

    #[test]
    fn load_directory_merges_multiple_files() {
        let dir = TempDir::new().unwrap();
        write_yaml(dir.path(), "a.yaml", "groups:\n  - name: g1\n");
        write_yaml(dir.path(), "b.yml", "groups:\n  - name: g2\n");
        write_yaml(dir.path(), "notes.txt", "ignore me");

        let cfg = load(dir.path()).unwrap();
        assert_eq!(cfg.groups.len(), 2);
        let names: Vec<&str> = cfg.groups.iter().map(|g| g.name.as_str()).collect();
        assert!(names.contains(&"g1"));
        assert!(names.contains(&"g2"));
    }

    #[test]
    fn load_empty_directory() {
        let dir = TempDir::new().unwrap();
        let cfg = load(dir.path()).unwrap();
        assert!(cfg.groups.is_empty());
    }

    #[test]
    fn load_invalid_yaml_returns_parse_error() {
        let dir = TempDir::new().unwrap();
        write_yaml(dir.path(), "bad.yaml", "groups:\n  - name: [\n");

        let err = load(&dir.path().join("bad.yaml")).unwrap_err();
        assert!(matches!(err, ConfigError::ParseError { .. }));
    }

    #[test]
    fn load_nonexistent_path_returns_invalid_path() {
        let err = load(Path::new("/nonexistent/path")).unwrap_err();
        assert!(matches!(err, ConfigError::InvalidPath { .. }));
    }

    #[test]
    fn load_file_with_empty_groups() {
        let dir = TempDir::new().unwrap();
        write_yaml(dir.path(), "empty.yaml", "groups: []\n");

        let cfg = load(&dir.path().join("empty.yaml")).unwrap();
        assert!(cfg.groups.is_empty());
    }

    #[test]
    fn load_file_stamps_source_path() {
        let dir = TempDir::new().unwrap();
        write_yaml(dir.path(), "test.yaml", "groups:\n  - name: a\n");

        let path = dir.path().join("test.yaml");
        let cfg = load(&path).unwrap();
        assert_eq!(cfg.groups[0].source_file, Some(path.display().to_string()));
    }
}
