use std::fmt;

/// Resource validation and lifecycle errors.
///
/// These cover issues with resource definitions (invalid names,
/// missing references, schema violations) — not API or config problems.
#[allow(dead_code)]
#[derive(Debug)]
pub enum ResourceError {
    /// A resource name violates naming rules.
    InvalidName {
        resource: String,
        name: String,
        reason: String,
    },

    /// A reference to another resource does not resolve.
    UnresolvedReference {
        resource: String,
        resource_name: String,
        referenced_kind: String,
        referenced_name: String,
    },

    /// A resource definition is missing a required field.
    MissingField {
        resource: String,
        resource_name: String,
        field: String,
    },

    /// Two resources of the same kind share a name (duplicate).
    DuplicateName { resource: String, name: String },

    /// The resource schema is invalid (wrong types, out-of-range values, etc.).
    SchemaViolation {
        resource: String,
        resource_name: String,
        details: String,
    },
}

impl fmt::Display for ResourceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidName {
                resource,
                name,
                reason,
            } => write!(
                f,
                "invalid {resource} name: '{name}'\n  \
                 reason: {reason}\n  \
                 help: resource names must be non-empty, contain only alphanumeric \
                 characters, hyphens, and underscores."
            ),
            Self::UnresolvedReference {
                resource,
                resource_name,
                referenced_kind,
                referenced_name,
            } => write!(
                f,
                "unresolved reference in {resource} '{resource_name}'\n  \
                 it references {referenced_kind} '{referenced_name}', but no such \
                 {referenced_kind} exists in the config.\n  \
                 help: ensure the referenced {referenced_kind} is defined before \
                 this {resource}, or check for typos."
            ),
            Self::MissingField {
                resource,
                resource_name,
                field,
            } => write!(
                f,
                "missing required field in {resource} '{resource_name}'\n  \
                 field: {field}\n  \
                 help: add the '{field}' field to the {resource} definition."
            ),
            Self::DuplicateName { resource, name } => write!(
                f,
                "duplicate {resource} name: '{name}'\n  \
                 help: each {resource} must have a unique name. Rename or remove \
                 the duplicate."
            ),
            Self::SchemaViolation {
                resource,
                resource_name,
                details,
            } => write!(
                f,
                "schema violation in {resource} '{resource_name}'\n  \
                 details: {details}\n  \
                 help: check the config schema for the correct types and allowed values."
            ),
        }
    }
}

impl std::error::Error for ResourceError {}

#[cfg(test)]
mod tests {
    use super::*;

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
}
