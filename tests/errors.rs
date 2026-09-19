use netstate::config::errors::ConfigError;
use netstate::errors::NetstateError;
use netstate::resources::errors::ResourceError;
use std::error::Error;

#[test]
fn config_error_display_contains_help() {
    let err = NetstateError::Config(ConfigError::FileNotFound {
        path: "test.yaml".to_string(),
    });
    let msg = err.to_string();
    assert!(msg.contains("not found"));
    assert!(msg.contains("help:"));
}

#[test]
fn resource_error_display_contains_help() {
    let err = NetstateError::Resource(ResourceError::InvalidName {
        resource: "group".to_string(),
        name: "bad name".to_string(),
        reason: "has spaces".to_string(),
    });
    let msg = err.to_string();
    assert!(msg.contains("invalid"));
    assert!(msg.contains("help:"));
}

#[test]
fn internal_error_display_mentions_bug_report() {
    let err = NetstateError::Internal("something broke".to_string());
    let msg = err.to_string();
    assert!(msg.contains("internal error"));
    assert!(msg.contains("bug in netstate"));
    assert!(msg.contains("https://"));
}

#[test]
fn io_error_display_contains_help() {
    let io_err = std::io::Error::new(std::io::ErrorKind::NotFound, "file missing");
    let err = NetstateError::Io(io_err);
    let msg = err.to_string();
    assert!(msg.contains("I/O error"));
    assert!(msg.contains("help:"));
}

#[test]
fn from_config_error() {
    let err: NetstateError = ConfigError::InvalidPath {
        path: "/bad".to_string(),
    }
    .into();
    assert!(matches!(err, NetstateError::Config(_)));
}

#[test]
fn from_resource_error() {
    let err: NetstateError = ResourceError::DuplicateName {
        resource: "group".to_string(),
        name: "dup".to_string(),
    }
    .into();
    assert!(matches!(err, NetstateError::Resource(_)));
}

#[test]
fn from_io_error() {
    let io_err = std::io::Error::other("oops");
    let err: NetstateError = io_err.into();
    assert!(matches!(err, NetstateError::Io(_)));
}

#[test]
fn source_returns_some_for_wrapped_errors() {
    let err = NetstateError::Config(ConfigError::InvalidPath {
        path: "/".to_string(),
    });
    assert!(err.source().is_some());
}

#[test]
fn source_returns_none_for_internal() {
    let err = NetstateError::Internal("test".to_string());
    assert!(err.source().is_none());
}

#[test]
fn unreconcilable_display_is_not_a_bug() {
    let err = NetstateError::Unreconcilable("peer 'x' is not in NetBird".into());
    let msg = err.to_string();
    assert!(msg.contains("cannot reconcile"));
    assert!(!msg.contains("internal error"));
    assert!(!msg.contains("bug"));
}
