use netstate::resources::errors::ResourceError;

#[test]
fn invalid_name_display() {
    let err = ResourceError::InvalidName {
        resource: "group".to_string(),
        name: "bad name".to_string(),
        reason: "has spaces".to_string(),
    };
    let msg = err.to_string();
    assert!(msg.contains("group"));
    assert!(msg.contains("bad name"));
    assert!(msg.contains("has spaces"));
    assert!(msg.contains("help:"));
}

#[test]
fn unresolved_reference_display() {
    let err = ResourceError::UnresolvedReference {
        resource: "policy".to_string(),
        resource_name: "allow-web".to_string(),
        referenced_kind: "group".to_string(),
        referenced_name: "missing-group".to_string(),
    };
    let msg = err.to_string();
    assert!(msg.contains("policy"));
    assert!(msg.contains("allow-web"));
    assert!(msg.contains("missing-group"));
    assert!(msg.contains("help:"));
}

#[test]
fn missing_field_display() {
    let err = ResourceError::MissingField {
        resource: "group".to_string(),
        resource_name: "prod".to_string(),
        field: "name".to_string(),
    };
    let msg = err.to_string();
    assert!(msg.contains("prod"));
    assert!(msg.contains("name"));
    assert!(msg.contains("help:"));
}

#[test]
fn duplicate_name_display() {
    let err = ResourceError::DuplicateName {
        resource: "group".to_string(),
        name: "prod".to_string(),
    };
    let msg = err.to_string();
    assert!(msg.contains("group"));
    assert!(msg.contains("prod"));
    assert!(msg.contains("duplicate"));
    assert!(msg.contains("help:"));
}

#[test]
fn schema_violation_display() {
    let err = ResourceError::SchemaViolation {
        resource: "policy".to_string(),
        resource_name: "allow-web".to_string(),
        details: "port must be a number".to_string(),
    };
    let msg = err.to_string();
    assert!(msg.contains("policy"));
    assert!(msg.contains("allow-web"));
    assert!(msg.contains("port must be a number"));
    assert!(msg.contains("help:"));
}
