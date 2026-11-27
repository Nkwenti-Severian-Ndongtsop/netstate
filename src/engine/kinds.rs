/// Resource kinds used for ledger keys, scope checks, and error messages.
///
/// Defined in `crate::resources` (the bottom of the dependency stack) and
/// re-exported here so the engine keeps a single short import path while
/// avoiding a resources → engine dependency.
pub use crate::resources::{
    KIND_DNS_SETTINGS, KIND_GROUP, KIND_NAMESERVER_GROUP, KIND_NETWORK, KIND_PEER, KIND_POLICY,
    KIND_POSTURE_CHECK, KIND_SETUP_KEY,
};
