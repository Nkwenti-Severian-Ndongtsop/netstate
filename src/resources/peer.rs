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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_peer_valid() {
        let peer = Peer {
            name: "web-01".to_string(),
            description: "Web tier".to_string(),
            source_file: None,
        };
        assert!(peer.validate().is_ok());
    }

    #[test]
    fn validate_peer_empty_name() {
        let peer = Peer {
            name: String::new(),
            description: String::new(),
            source_file: None,
        };
        assert!(peer.validate().is_err());
    }

    #[test]
    fn validate_peer_invalid_name_chars() {
        let peer = Peer {
            name: "bad name".to_string(),
            description: String::new(),
            source_file: None,
        };
        assert!(peer.validate().is_err());
    }

    #[test]
    fn peer_deserialize_with_defaults() {
        let yaml = "name: db-01\n";
        let peer: Peer = serde_yaml::from_str(yaml).unwrap();
        assert_eq!(peer.name, "db-01");
        assert!(peer.description.is_empty());
    }
}
