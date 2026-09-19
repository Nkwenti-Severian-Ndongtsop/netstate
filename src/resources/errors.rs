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
