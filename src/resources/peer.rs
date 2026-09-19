use serde::{Deserialize, Serialize};

use crate::resources::errors::ResourceError;
use crate::resources::names::validate_name;
use crate::resources::Resource;

/// A NetBird peer: a device enrolled in the network.
///
/// v0.3 only *reads* peers. netstate never creates, renames, or deletes
/// peers — a peer must already exist in NetBird (it is installed there via
/// the NetBird agent). What netstate reconciles is each peer's *group
/// membership*, declared through the `groups[].peers` list (a group owns its
/// member peer names).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Peer {
    pub name: String,

    /// Optional human description. Local metadata only; the NetBird peer API
    /// has no description field we could write back.
    #[serde(default)]
    pub description: String,

    /// Path to the YAML file this peer was loaded from.
    /// Set by the config loader; not serialized.
    #[serde(skip)]
    pub source_file: Option<String>,
}

impl Peer {
    /// Validate the peer definition.
    pub fn validate(&self) -> Result<(), ResourceError> {
        validate_name("peer", &self.name)
    }
}

impl Resource for Peer {
    fn name(&self) -> &str {
        &self.name
    }

    fn validate(&self) -> Result<(), ResourceError> {
        self.validate()
    }
}
