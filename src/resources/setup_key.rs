use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::resources::errors::ResourceError;
use crate::resources::names::validate_name;
use crate::resources::{Resource, KIND_GROUP, KIND_SETUP_KEY};

/// NetBird setup-key type.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SetupKeyType {
    /// Usable once.
    OneOff,
    /// Usable multiple times, subject to `usage_limit`.
    Reusable,
}

impl SetupKeyType {
    pub fn as_str(self) -> &'static str {
        match self {
            SetupKeyType::OneOff => "one-off",
            SetupKeyType::Reusable => "reusable",
        }
    }
}

/// A NetBird setup key: an enrollment token that automatically assigns peers
/// to the listed groups.
///
/// **Security:** the plaintext key is returned only when it is created and is
/// never written to the ledger or logs. Set `NETSTATE_SHOW_SETUP_KEYS=1` to
/// print it once on creation; otherwise retrieve it from the NetBird dashboard.
///
/// The create-only fields (`type`, `expires_in`, `usage_limit`, `ephemeral`,
/// `allow_extra_dns_labels`) are applied at creation and are not updated in
/// place. `revoked` and `auto_groups` are reconciled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetupKey {
    pub name: String,

    #[serde(rename = "type")]
    pub key_type: SetupKeyType,

    /// Lifetime in seconds. NetBird allows 86400..=31536000 (1 day to 1 year).
    pub expires_in: u64,

    /// Declared group names auto-assigned to peers registered with this key.
    #[serde(default)]
    pub auto_groups: Vec<String>,

    /// Maximum uses; 0 means unlimited.
    #[serde(default)]
    pub usage_limit: u32,

    #[serde(default)]
    pub ephemeral: bool,

    #[serde(default)]
    pub allow_extra_dns_labels: bool,

    #[serde(default)]
    pub revoked: bool,

    #[serde(skip)]
    pub source_file: Option<String>,
}

/// Canonical, comparable form of a setup key.
///
/// Only fields NetBird can update in place are compared: revocation and
/// auto-assigned groups. Create-only fields are intentionally excluded.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SetupKeySpec {
    pub revoked: bool,
    /// Sorted group names.
    pub auto_groups: Vec<String>,
}

pub fn declared_setup_key_spec(key: &SetupKey) -> SetupKeySpec {
    let mut groups = key.auto_groups.clone();
    groups.sort();
    SetupKeySpec {
        revoked: key.revoked,
        auto_groups: groups,
    }
}

impl SetupKey {
    fn violation(&self, details: impl Into<String>) -> ResourceError {
        ResourceError::SchemaViolation {
            resource: KIND_SETUP_KEY.to_string(),
            resource_name: self.name.clone(),
            details: details.into(),
        }
    }
}

impl Resource for SetupKey {
    fn name(&self) -> &str {
        &self.name
    }

    fn validate(&self) -> Result<(), ResourceError> {
        validate_name(KIND_SETUP_KEY, &self.name)?;

        if !(86400..=31536000).contains(&self.expires_in) {
            return Err(self.violation(format!(
                "expires_in must be between 86400 and 31536000 seconds (got {})",
                self.expires_in
            )));
        }

        let mut seen = HashSet::new();
        for group in &self.auto_groups {
            validate_name(KIND_GROUP, group)?;
            if !seen.insert(group) {
                return Err(ResourceError::DuplicateName {
                    resource: format!("setup key '{}' auto group", self.name),
                    name: group.clone(),
                });
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key() -> SetupKey {
        SetupKey {
            name: "ci".to_string(),
            key_type: SetupKeyType::Reusable,
            expires_in: 2592000,
            auto_groups: vec!["ci".to_string()],
            usage_limit: 0,
            ephemeral: true,
            allow_extra_dns_labels: false,
            revoked: false,
            source_file: None,
        }
    }

    #[test]
    fn valid_key_passes() {
        key().validate().unwrap();
    }

    #[test]
    fn yaml_parses_type_and_defaults() {
        let key: SetupKey = serde_yaml::from_str(
            r#"
name: ci
type: one-off
expires_in: 86400
auto_groups: [ci]
"#,
        )
        .unwrap();
        assert_eq!(key.key_type, SetupKeyType::OneOff);
        assert_eq!(key.usage_limit, 0);
        assert!(!key.ephemeral);
        assert!(!key.revoked);
    }

    #[test]
    fn expires_in_must_be_within_range() {
        let mut key = key();
        key.expires_in = 86399;
        assert!(key.validate().is_err());
        key.expires_in = 31536001;
        assert!(key.validate().is_err());
    }

    #[test]
    fn duplicate_auto_groups_are_rejected() {
        let mut key = key();
        key.auto_groups.push("ci".to_string());
        assert!(key.validate().is_err());
    }

    #[test]
    fn canonicalization_sorts_groups() {
        let a = SetupKey {
            auto_groups: vec!["b".into(), "a".into()],
            ..key()
        };
        let mut b = a.clone();
        b.auto_groups.reverse();
        assert_eq!(declared_setup_key_spec(&a), declared_setup_key_spec(&b));
    }
}
