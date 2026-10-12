use crate::resources::errors::ResourceError;

/// Validate a resource name shared across resource kinds (groups, peers,
/// policies).
///
/// NetBird's only constraint on names is that they be non-empty — the API
/// accepts spaces, symbols, unicode, slashes, and long names. To keep
/// netstate from rejecting anything NetBird allows, we mirror that rule
/// exactly: a name is valid iff it is non-empty.
pub fn validate_name(resource: &str, name: &str) -> Result<(), ResourceError> {
    if name.is_empty() {
        return Err(ResourceError::InvalidName {
            resource: resource.to_string(),
            name: name.to_string(),
            reason: "name must not be empty".to_string(),
        });
    }

    Ok(())
}
