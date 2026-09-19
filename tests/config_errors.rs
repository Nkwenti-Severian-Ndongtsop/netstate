use netstate::config::errors::ConfigError;

#[test]
fn file_not_found_display() {
    let err = ConfigError::FileNotFound {
        path: "cfg.yaml".to_string(),
    };
    let msg = err.to_string();
    assert!(msg.contains("cfg.yaml"));
    assert!(msg.contains("not found"));
    assert!(msg.contains("help:"));
}

#[test]
fn file_unreadable_display() {
    let io_err = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "denied");
    let err = ConfigError::FileUnreadable {
        path: "secret.yaml".to_string(),
        source: io_err,
    };
    let msg = err.to_string();
    assert!(msg.contains("secret.yaml"));
    assert!(msg.contains("cannot read"));
    assert!(msg.contains("help:"));
}

#[test]
fn parse_error_display() {
    let err = ConfigError::ParseError {
        path: "bad.yaml".to_string(),
        details: "unexpected token".to_string(),
    };
    let msg = err.to_string();
    assert!(msg.contains("bad.yaml"));
    assert!(msg.contains("unexpected token"));
    assert!(msg.contains("help:"));
}

#[test]
fn invalid_field_display() {
    let err = ConfigError::InvalidField {
        path: "config.yaml".to_string(),
        field: "mode".to_string(),
        reason: "must be review or reject".to_string(),
    };
    let msg = err.to_string();
    assert!(msg.contains("mode"));
    assert!(msg.contains("must be review or reject"));
    assert!(msg.contains("help:"));
}

#[test]
fn invalid_path_display() {
    let err = ConfigError::InvalidPath {
        path: "/not/real".to_string(),
    };
    let msg = err.to_string();
    assert!(msg.contains("/not/real"));
    assert!(msg.contains("neither a file nor a directory"));
    assert!(msg.contains("help:"));
}

#[test]
fn from_serde_yaml_error() {
    let yaml_err = serde_yaml::from_str::<serde_json::Value>(": invalid").unwrap_err();
    let err = ConfigError::from(yaml_err);
    assert!(matches!(err, ConfigError::ParseError { .. }));
}

#[test]
fn from_serde_json_error() {
    let json_err = serde_json::from_str::<serde_json::Value>("{ bad }").unwrap_err();
    let err = ConfigError::from(json_err);
    assert!(matches!(err, ConfigError::ParseError { .. }));
}
