use serde::{Deserialize, Serialize};

use crate::resources::errors::ResourceError;

/// A NetBird group: a named collection of peers.
///
/// Groups are the foundation of NetBird access control — policies
/// reference groups to define source/destination rules.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Group {
    pub name: String,

    #[serde(default)]
    pub description: String,

    /// Peer names that belong to this group.
    /// In v0.1 these are declared but not yet reconciled (peers are
    /// managed in v0.3).
    #[serde(default)]
    pub peers: Vec<String>,

    /// Path to the YAML file this group was loaded from.
    /// Set by the config loader; not serialized.
    #[serde(skip)]
    pub source_file: Option<String>,
}

impl Group {
    /// Validate the group definition. Checks:
    /// - Name is non-empty and contains only allowed characters.
    /// - Description, if present, is non-empty.
    pub fn validate(&self) -> Result<(), ResourceError> {
        validate_name(&self.name)?;

        if self.description.is_empty() {
            tracing::debug!(
                group = %self.name,
                "group has no description (non-fatal, but recommended)"
            );
        }

        Ok(())
    }
}

/// Validate a resource name: non-empty, alphanumeric/hyphens/underscores only.
fn validate_name(name: &str) -> Result<(), ResourceError> {
    if name.is_empty() {
        return Err(ResourceError::InvalidName {
            resource: "group".to_string(),
            name: name.to_string(),
            reason: "name must not be empty".to_string(),
        });
    }

    if !name
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(ResourceError::InvalidName {
            resource: "group".to_string(),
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
        assert!(validate_name("my-group").is_ok());
        assert!(validate_name("group_1").is_ok());
        assert!(validate_name("prod").is_ok());
    }

    #[test]
    fn invalid_names() {
        assert!(validate_name("").is_err());
        assert!(validate_name("my group").is_err());
        assert!(validate_name("group/v2").is_err());
        assert!(validate_name("group:prod").is_err());
    }
}
