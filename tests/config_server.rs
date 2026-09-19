use netstate::config::errors::ConfigError;
use netstate::config::server::load;
use std::fs;
use std::path::Path;
use tempfile::TempDir;

fn write_yaml(dir: &Path, name: &str, content: &str) {
    fs::write(dir.join(name), content).unwrap();
}

#[test]
fn load_single_file() {
    let dir = TempDir::new().unwrap();
    let yaml = "groups:\n  - name: prod\n    description: Production\n    peers:\n      - web-01\n";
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

#[test]
fn load_single_file_with_policies() {
    let dir = TempDir::new().unwrap();
    let yaml = "groups:\n  - name: prod\npolicies:\n  - name: allow-ssh\n    enabled: true\n    rules:\n      - name: ssh\n        action: accept\n        protocol: tcp\n        ports: [\"22\"]\n        sources: [admins]\n        destinations: [prod]\n";
    write_yaml(dir.path(), "config.yaml", yaml);

    let cfg = load(&dir.path().join("config.yaml")).unwrap();
    assert_eq!(cfg.policies.len(), 1);
    assert_eq!(cfg.policies[0].name, "allow-ssh");
    assert_eq!(cfg.policies[0].rules.len(), 1);
    assert_eq!(cfg.policies[0].rules[0].sources, vec!["admins"]);
    assert!(cfg.policies[0].source_file.is_some());
}

#[test]
fn load_directory_merges_policies() {
    let dir = TempDir::new().unwrap();
    write_yaml(dir.path(), "a.yaml", "policies:\n  - name: p1\n    rules:\n      - name: r\n        action: accept\n        protocol: all\n        sources: [admin]\n        destinations: [all]\n");
    write_yaml(dir.path(), "b.yaml", "policies:\n  - name: p2\n    rules:\n      - name: r\n        action: accept\n        protocol: all\n        sources: [admin]\n        destinations: [all]\n");

    let cfg = load(dir.path()).unwrap();
    let names: Vec<&str> = cfg.policies.iter().map(|p| p.name.as_str()).collect();
    assert!(names.contains(&"p1"));
    assert!(names.contains(&"p2"));
}
