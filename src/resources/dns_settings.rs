use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::resources::errors::ResourceError;
use crate::resources::names::validate_name;
use crate::resources::{Resource, KIND_DNS_SETTINGS, KIND_GROUP};

/// Account-level DNS settings.
///
/// This is a singleton: declare it once under the top-level `dns_settings:` key.
/// It currently controls which groups have NetBird DNS management disabled.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DnsSettings {
    /// Declared group names whose DNS management is disabled.
    #[serde(default)]
    pub disabled_management_groups: Vec<String>,

    /// Path to the YAML file this singleton was loaded from.
    /// Set by the config loader; not serialized.
    #[serde(skip)]
    pub source_file: Option<String>,
}

/// Canonical, comparable form of the DNS settings singleton.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DnsSettingsSpec {
    /// Sorted group names.
    pub disabled_management_groups: Vec<String>,
}

pub fn declared_dns_settings_spec(settings: &DnsSettings) -> DnsSettingsSpec {
    let mut groups = settings.disabled_management_groups.clone();
    groups.sort();
    DnsSettingsSpec {
        disabled_management_groups: groups,
    }
}

impl DnsSettings {
    fn violation(&self, details: impl Into<String>) -> ResourceError {
        ResourceError::SchemaViolation {
            resource: KIND_DNS_SETTINGS.to_string(),
            resource_name: "default".to_string(),
            details: details.into(),
        }
    }
}

impl Resource for DnsSettings {
    /// The singleton's ledger name.
    fn name(&self) -> &str {
        "default"
    }

    fn validate(&self) -> Result<(), ResourceError> {
        let mut seen = HashSet::new();
        for group in &self.disabled_management_groups {
            validate_name(KIND_GROUP, group)?;
            if !seen.insert(group) {
                return Err(self.violation(format!(
                    "duplicate disabled_management_groups entry '{group}'"
                )));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_settings_are_valid() {
        DnsSettings::default().validate().unwrap();
    }

    #[test]
    fn valid_groups_pass() {
        DnsSettings {
            disabled_management_groups: vec!["prod".to_string(), "staging".to_string()],
            source_file: None,
        }
        .validate()
        .unwrap();
    }

    #[test]
    fn empty_group_name_is_rejected() {
        let settings = DnsSettings {
            disabled_management_groups: vec![String::new()],
            source_file: None,
        };
        assert!(settings.validate().is_err());
    }

    #[test]
    fn duplicate_groups_are_rejected() {
        let settings = DnsSettings {
            disabled_management_groups: vec!["prod".to_string(), "prod".to_string()],
            source_file: None,
        };
        assert!(settings.validate().is_err());
    }

    #[test]
    fn canonicalization_sorts_groups() {
        let a = DnsSettings {
            disabled_management_groups: vec!["b".into(), "a".into()],
            source_file: None,
        };
        let mut b = a.clone();
        b.disabled_management_groups.reverse();
        assert_eq!(
            declared_dns_settings_spec(&a),
            declared_dns_settings_spec(&b)
        );
    }
}
