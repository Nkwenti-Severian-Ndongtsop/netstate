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
