use netstate::resources::errors::ResourceError;
use netstate::resources::names::validate_name;

#[test]
fn valid_names() {
    assert!(validate_name("group", "my-group").is_ok());
    assert!(validate_name("peer", "peer_1").is_ok());
    assert!(validate_name("group", "prod").is_ok());
    assert!(validate_name("peer", "A").is_ok());
    assert!(validate_name("group", "web-01_prod").is_ok());
}

#[test]
fn netbird_lenient_names_are_valid() {
    // NetBird accepts these; netstate must not reject what NetBird allows.
    assert!(validate_name("group", "my group").is_ok());
    assert!(validate_name("group", "group/v2").is_ok());
    assert!(validate_name("peer", "group:prod").is_ok());
    assert!(validate_name("group", "group@prod").is_ok());
    assert!(validate_name("group", "bad name with spaces!!").is_ok());
    assert!(validate_name("group", "café").is_ok());
    assert!(validate_name("group", "   ").is_ok());
}

#[test]
fn invalid_names() {
    // The only rule NetBird enforces is non-empty.
    assert!(validate_name("peer", "").is_err());
}

#[test]
fn error_carries_resource_kind() {
    let err = validate_name("peer", "").unwrap_err();
    matches!(err, ResourceError::InvalidName { ref resource, .. } if resource == "peer");
}
