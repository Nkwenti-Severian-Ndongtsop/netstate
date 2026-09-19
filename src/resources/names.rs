use crate::resources::errors::ResourceError;

/// Validate a resource name shared across resource kinds (groups, peers,
/// policies).
///
/// Names must be non-empty and contain only ASCII alphanumerics, hyphens, and
/// underscores. NetBird enforces similar constraints on names it accepts.
pub fn validate_name(resource: &str, name: &str) -> Result<(), ResourceError> {
    if name.is_empty() {
        return Err(ResourceError::InvalidName {
            resource: resource.to_string(),
            name: name.to_string(),
            reason: "name must not be empty".to_string(),
        });
    }

    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(ResourceError::InvalidName {
            resource: resource.to_string(),
            name: name.to_string(),
            reason: format!(
                "name contains invalid characters: '{name}'. \
                 only ASCII alphanumeric, hyphens, and underscores are allowed."
            ),
        });
    }

    Ok(())
}
