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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_names() {
        assert!(validate_name("group", "my-group").is_ok());
        assert!(validate_name("peer", "peer_1").is_ok());
        assert!(validate_name("group", "prod").is_ok());
        assert!(validate_name("peer", "A").is_ok());
        assert!(validate_name("group", "web-01_prod").is_ok());
    }

    #[test]
    fn invalid_names() {
        assert!(validate_name("peer", "").is_err());
        assert!(validate_name("group", "my group").is_err());
        assert!(validate_name("group", "group/v2").is_err());
        assert!(validate_name("peer", "group:prod").is_err());
        assert!(validate_name("group", "group@prod").is_err());
    }

    #[test]
    fn error_carries_resource_kind() {
        let err = validate_name("peer", "bad name").unwrap_err();
        matches!(err, ResourceError::InvalidName { ref resource, .. } if resource == "peer");
    }
}
