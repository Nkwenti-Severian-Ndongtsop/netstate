mod dns_settings;
mod groups;
mod nameserver_groups;
mod networks;
mod policies;
mod posture_checks;
mod setup_keys;

pub use dns_settings::{classify_dns_settings, live_dns_settings_spec};
pub use groups::classify_groups;
pub use nameserver_groups::{
    classify_nameserver_groups, live_nameserver_group_spec, summarize_nameserver_group_spec,
};
pub use networks::{classify_networks, live_network_spec, summarize_network_spec};
pub use policies::{classify_policies, live_policy_spec, policy_specs_equal};
pub use posture_checks::classify_posture_checks;
pub use setup_keys::{classify_setup_keys, live_setup_key_spec};

/// How a declared resource relates to its live NetBird state, uniformly
/// across resource kinds (groups, policies, posture checks, ...).
///
/// The `kind` tag lets callers render kind-aware output and lets the ledger
/// key on `kind/name` without the engine special-casing each resource type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResourceStatus {
    /// Declared and live, and their specs match. Nothing to do.
    InSync { kind: &'static str, name: String },
    /// Declared but not live, and never applied by netstate. Normal create.
    DeclaredNew { kind: &'static str, name: String },
    /// Live but not declared. Created outside the config file.
    ManualNew { kind: &'static str, name: String },
    /// Declared and live, but the live spec differs from the declared one.
    ManualModified {
        kind: &'static str,
        name: String,
        /// Declared spec summary lines (human-readable, deterministic).
        declared: Vec<String>,
        /// Live spec summary lines (human-readable, deterministic).
        live: Vec<String>,
    },
    /// Declared, previously applied by netstate, but now missing live. It was
    /// deleted outside the config file.
    ManualDeleted { kind: &'static str, name: String },
}

impl ResourceStatus {
    pub fn name(&self) -> &str {
        match self {
            ResourceStatus::InSync { name, .. }
            | ResourceStatus::DeclaredNew { name, .. }
            | ResourceStatus::ManualNew { name, .. }
            | ResourceStatus::ManualModified { name, .. }
            | ResourceStatus::ManualDeleted { name, .. } => name,
        }
    }

    pub fn kind(&self) -> &'static str {
        match self {
            ResourceStatus::InSync { kind, .. }
            | ResourceStatus::DeclaredNew { kind, .. }
            | ResourceStatus::ManualNew { kind, .. }
            | ResourceStatus::ManualModified { kind, .. }
            | ResourceStatus::ManualDeleted { kind, .. } => kind,
        }
    }

    /// Whether this status represents a change made outside the config file.
    pub fn is_manual(&self) -> bool {
        matches!(
            self,
            ResourceStatus::ManualNew { .. }
                | ResourceStatus::ManualModified { .. }
                | ResourceStatus::ManualDeleted { .. }
        )
    }
}

/// Sort a string list for order-insensitive comparison.
pub(crate) fn sorted(names: &[String]) -> Vec<String> {
    let mut sorted = names.to_vec();
    sorted.sort();
    sorted
}
