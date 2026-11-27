use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::Digest;

use crate::errors::NetstateError;
use crate::resources::dns_settings::DnsSettingsSpec;
use crate::resources::nameserver_group::NameserverGroupSpec;
use crate::resources::network::NetworkSpec;
use crate::resources::policy::PolicySpec;
use crate::resources::posture_check::PostureChecks;
use crate::resources::setup_key::SetupKeySpec;

/// Version of the on-disk ledger format.
pub const STATE_VERSION: u32 = 1;

/// Canonical hash of any serde-serializable spec value.
///
/// serde_json serializes object keys in sorted order (without the
/// "preserve_order" feature), so hashing is stable across runs and machines.
/// Spec types must normalize list ordering themselves before being hashed
/// (see `group_spec_hash`, `policy_spec_hash`, and the `PolicySpec` builders).
pub fn spec_hash(value: &impl Serialize) -> String {
    let bytes = serde_json::to_vec(value).expect("spec serialization cannot fail");
    let mut hasher = sha2::Sha256::new();
    hasher.update(&bytes);
    hex_encode(&hasher.finalize())
}

/// Canonical hash for a group's declared spec.
///
/// `peers` is sorted so that a reordering of the YAML list does not change
/// the hash.
pub fn group_spec_hash(name: &str, peers: &[String]) -> String {
    let mut sorted = peers.to_vec();
    sorted.sort();

    spec_hash(&serde_json::json!({ "name": name, "peers": sorted }))
}

/// Canonical hash for a policy's declared/live spec.
pub fn policy_spec_hash(spec: &PolicySpec) -> String {
    spec_hash(spec)
}

/// Canonical hash for a setup key's mutable spec.
pub fn setup_key_spec_hash(spec: &SetupKeySpec) -> String {
    spec_hash(spec)
}

/// Canonical hash for the DNS settings singleton.
pub fn dns_settings_spec_hash(spec: &DnsSettingsSpec) -> String {
    spec_hash(spec)
}

/// Canonical hash for a nameserver group's declared/live spec.
pub fn nameserver_group_spec_hash(spec: &NameserverGroupSpec) -> String {
    spec_hash(spec)
}

/// Canonical hash for a network's declared/live spec.
pub fn network_spec_hash(spec: &NetworkSpec) -> String {
    spec_hash(spec)
}

/// Canonical hash for a posture check's conditions.
///
/// Order-insensitive lists (locations, ranges, processes, certificates) are
/// sorted first, because the API may return them in a different order than we
/// sent them.
pub fn posture_check_spec_hash(checks: &PostureChecks) -> String {
    spec_hash(&checks.canonicalized())
}

pub fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Where a resource's current live state came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    /// Declared in the config repo and applied by netstate.
    Declared,
    /// Created/changed outside the config file (dashboard / direct API).
    #[default]
    Manual,
}

/// How a resource's live state is treated by future `apply` runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    /// Declared state was last applied; live matches declared.
    Applied,
    /// Manual change detected; awaits an explicit keep/discard decision.
    #[default]
    Pending,
    /// The manual change was accepted and adopted.
    Keep,
    /// The manual change was rejected; declared state will be restored.
    Discard,
}

/// One immutable event in a resource's history.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEvent {
    /// Unix time (seconds) when the event was recorded. Atomic enough for
    /// ordering history on a single repo; RFC 3339 formatting comes later.
    pub at: String,
    /// Short event name: `apply` | `manual_detected` | `keep` | `discard`.
    pub event: String,
    /// Human-readable context (which fields changed, which decision, ...).
    pub detail: String,
}

/// Per-resource ledger entry.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// Hash of the declared spec currently in the config repo.
    #[serde(default)]
    pub declared_hash: Option<String>,
    /// Hash of the spec that netstate last applied (when it owns the live state).
    #[serde(default)]
    pub applied_hash: Option<String>,
    #[serde(default)]
    pub origin: Origin,
    #[serde(default)]
    pub decision: Decision,
    #[serde(default)]
    pub history: Vec<HistoryEvent>,
}

impl Entry {
    pub fn new() -> Self {
        Self {
            declared_hash: None,
            applied_hash: None,
            origin: Origin::Manual,
            decision: Decision::Pending,
            history: Vec::new(),
        }
    }

    /// Whether this resource has ever been applied by netstate.
    pub fn has_applied(&self) -> bool {
        self.applied_hash.is_some()
    }
}

impl Default for Entry {
    fn default() -> Self {
        Self::new()
    }
}

/// The append-only ledger of everything netstate knows about live resources.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ledger {
    pub version: u32,
    /// Keyed by `"{kind}/{name}"`, e.g. `"group/prod-servers"`.
    pub resources: BTreeMap<String, Entry>,
}

impl Default for Ledger {
    fn default() -> Self {
        Self {
            version: STATE_VERSION,
            resources: BTreeMap::new(),
        }
    }
}

impl Ledger {
    /// The ledger key for a resource of `kind` with `name`.
    pub fn key(kind: &str, name: &str) -> String {
        format!("{kind}/{name}")
    }

    pub fn entry(&self, key: &str) -> Option<&Entry> {
        self.resources.get(key)
    }

    /// Get the entry for `key`, creating an empty one if absent.
    pub fn entry_mut_or_default(&mut self, key: &str) -> &mut Entry {
        self.resources.entry(key.to_string()).or_default()
    }
}

/// Read/write access to the ledder file.
///
/// The ledger is tool-owned and intended to be committed to the config repo
/// alongside the declarations — it is the durable record driving `plan` /
/// `review` / `apply`. It never contains secrets.
#[derive(Debug, Clone)]
pub struct StateStore {
    path: PathBuf,
}

impl StateStore {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Load the ledger, returning an empty default if it does not exist yet.
    pub fn load(&self) -> Result<Ledger, NetstateError> {
        let content = match std::fs::read_to_string(&self.path) {
            Ok(c) => c,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                tracing::debug!(path = %self.path.display(), "no existing ledger; starting fresh");
                return Ok(Ledger::default());
            }
            Err(e) => {
                return Err(NetstateError::Io(e));
            }
        };

        let ledger: Ledger = serde_json::from_str(&content).map_err(|e| {
            NetstateError::Internal(format!(
                "failed to parse ledger at {}: {e}",
                self.path.display()
            ))
        })?;

        if ledger.version != STATE_VERSION {
            return Err(NetstateError::Internal(format!(
                "ledger at {} has version {} but this build expects {}; \
                 migrate the ledger before continuing",
                self.path.display(),
                ledger.version,
                STATE_VERSION
            )));
        }

        Ok(ledger)
    }

    /// Atomically persist the ledger to disk.
    pub fn save(&self, ledger: &Ledger) -> Result<(), NetstateError> {
        let json = serde_json::to_string_pretty(ledger)
            .map_err(|e| NetstateError::Internal(format!("failed to serialize ledger: {e}")))?;

        if let Some(parent) = self.path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent).map_err(NetstateError::Io)?;
            }
        }

        // Write to a temp file in the same directory, then rename, so a crash
        // mid-write never leaves a truncated ledger behind.
        let tmp = self
            .path
            .with_file_name(format!(".{}.tmp", self.file_name()));
        std::fs::write(&tmp, json).map_err(NetstateError::Io)?;
        std::fs::rename(&tmp, &self.path).map_err(NetstateError::Io)?;

        tracing::debug!(path = %self.path.display(), "ledger saved");
        Ok(())
    }

    fn file_name(&self) -> String {
        self.path
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| "state.json".to_string())
    }
}

/// Current unix time in seconds, as a string suitable for history ordering.
pub fn now_epoch_secs() -> String {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs().to_string())
        .unwrap_or_else(|_| "0".to_string())
}
