pub mod dns_settings;
pub mod errors;
pub mod group;
pub mod names;
pub mod nameserver_group;
pub mod network;
pub mod peer;
pub mod policy;
pub mod posture_check;
pub mod setup_key;

use crate::resources::errors::ResourceError;

/// Ledger/resource kinds. The single source of truth for the string values
/// used in ledger keys, scope checks, and error messages. `engine::kinds`
/// re-exports these so the engine never depends on resources internals.
pub const KIND_GROUP: &str = "group";
pub const KIND_PEER: &str = "peer";
pub const KIND_POLICY: &str = "policy";
pub const KIND_POSTURE_CHECK: &str = "posture_check";
pub const KIND_NETWORK: &str = "network";
pub const KIND_NAMESERVER_GROUP: &str = "nameserver_group";
pub const KIND_DNS_SETTINGS: &str = "dns_settings";
pub const KIND_SETUP_KEY: &str = "setup_key";

/// Common surface for every declarable NetBird resource.
///
/// Each resource module owns its field-level [`validate`] rules; the
/// dependency resolver uses this trait to run them uniformly before any
/// network call, and to detect duplicate names per kind.
pub trait Resource {
    /// Unique name within its kind.
    fn name(&self) -> &str;

    /// Field-level validation of this single resource definition.
    fn validate(&self) -> Result<(), ResourceError>;
}
