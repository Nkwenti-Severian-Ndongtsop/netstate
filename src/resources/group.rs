use serde::{Deserialize, Serialize};

use crate::resources::errors::ResourceError;
use crate::resources::names::validate_name;
use crate::resources::Resource;

/// A NetBird group: a named collection of peers.
///
/// Groups are the foundation of NetBird access control — policies
/// reference groups to define source/destination rules.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Group {
    pub name: String,

    #[serde(default)]
    pub description: String,

    /// Peer names that belong to this group. This is the single source of
    /// truth for group membership: netstate reconciles the live group's
    /// member list against these names (managed since v0.3). Every name must
    /// also be declared in the `peers:` section.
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
        validate_name("group", &self.name)?;

        if self.description.is_empty() {
            tracing::debug!(
                group = %self.name,
                "group has no description (non-fatal, but recommended)"
            );
        }

        Ok(())
    }
}

impl Resource for Group {
    fn name(&self) -> &str {
        &self.name
    }

    fn validate(&self) -> Result<(), ResourceError> {
        self.validate()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_names() {
        assert!(validate_name("group", "my-group").is_ok());
        assert!(validate_name("group", "group_1").is_ok());
        assert!(validate_name("group", "prod").is_ok());
        assert!(validate_name("group", "A").is_ok());
        assert!(validate_name("group", "web-01_prod").is_ok());
    }

    #[test]
    fn invalid_names() {
        assert!(validate_name("group", "").is_err());
        assert!(validate_name("group", "my group").is_err());
        assert!(validate_name("group", "group/v2").is_err());
        assert!(validate_name("group", "group:prod").is_err());
        assert!(validate_name("group", "group@prod").is_err());
    }

    #[test]
    fn validate_group_valid() {
        let group = Group {
            name: "prod-servers".to_string(),
            description: "Production servers".to_string(),
            peers: vec!["web-01".to_string()],
            source_file: None,
        };
        assert!(group.validate().is_ok());
    }

    #[test]
    fn validate_group_empty_name() {
        let group = Group {
            name: "".to_string(),
            description: "desc".to_string(),
            peers: vec![],
            source_file: None,
        };
        assert!(group.validate().is_err());
    }

    #[test]
    fn validate_group_invalid_name_chars() {
        let group = Group {
            name: "has space".to_string(),
            description: "desc".to_string(),
            peers: vec![],
            source_file: None,
        };
        assert!(group.validate().is_err());
    }

    #[test]
    fn validate_group_empty_description_is_ok() {
        let group = Group {
            name: "ok".to_string(),
            description: String::new(),
            peers: vec![],
            source_file: None,
        };
        assert!(group.validate().is_ok());
    }

    #[test]
    fn group_serialization_roundtrip() {
        let group = Group {
            name: "test".to_string(),
            description: "Test group".to_string(),
            peers: vec!["p1".to_string(), "p2".to_string()],
            source_file: None,
        };
        let yaml = serde_yaml::to_string(&group).unwrap();
        let deserialized: Group = serde_yaml::from_str(&yaml).unwrap();
        assert_eq!(deserialized.name, "test");
        assert_eq!(deserialized.peers, vec!["p1", "p2"]);
    }

    #[test]
    fn group_deserialize_with_defaults() {
        let yaml = "name: mygroup\n";
        let group: Group = serde_yaml::from_str(yaml).unwrap();
        assert_eq!(group.name, "mygroup");
        assert!(group.description.is_empty());
        assert!(group.peers.is_empty());
    }
}
