use std::collections::HashMap;

use crate::api::dns_settings::DnsSettingsBody;
use crate::engine::state::Ledger;
use crate::resources::dns_settings::{declared_dns_settings_spec, DnsSettings, DnsSettingsSpec};

use super::ResourceStatus;

/// Classify the DNS settings singleton.
///
/// Settings always exist server-side (possibly empty), so a declared value that
/// differs from the live value is a **first declaration** (`DeclaredNew`) when
/// the ledger has never applied it, and **drift** (`ManualModified`) after a
/// successful apply.
pub fn classify_dns_settings(
    declared: Option<&DnsSettings>,
    live: &DnsSettingsBody,
    group_names_by_id: &HashMap<String, String>,
    ledger: &Ledger,
) -> Vec<ResourceStatus> {
    let Some(settings) = declared else {
        return Vec::new();
    };

    let kind = crate::resources::KIND_DNS_SETTINGS;
    let name = "default";
    let declared_spec = declared_dns_settings_spec(settings);
    let live_spec = live_dns_settings_spec(live, group_names_by_id);

    if declared_spec == live_spec {
        tracing::debug!(dns_settings = name, "classified in_sync");
        return vec![ResourceStatus::InSync {
            kind,
            name: name.to_string(),
        }];
    }

    if !ledger
        .entry(&Ledger::key(kind, name))
        .is_some_and(|entry| entry.has_applied())
    {
        tracing::debug!(
            dns_settings = name,
            "classified declared_new (first declaration)"
        );
        return vec![ResourceStatus::DeclaredNew {
            kind,
            name: name.to_string(),
        }];
    }

    tracing::debug!(
        dns_settings = name,
        "classified manual_modified (declared differs from live)"
    );
    vec![ResourceStatus::ManualModified {
        kind,
        name: name.to_string(),
        declared: summarize_dns_settings_spec(&declared_spec),
        live: summarize_dns_settings_spec(&live_spec),
    }]
}

/// Build the canonical spec for the live DNS settings.
pub fn live_dns_settings_spec(
    body: &DnsSettingsBody,
    group_names_by_id: &HashMap<String, String>,
) -> DnsSettingsSpec {
    let mut groups: Vec<String> = body
        .disabled_management_groups
        .iter()
        .map(|id| {
            group_names_by_id
                .get(id)
                .cloned()
                .unwrap_or_else(|| id.clone())
        })
        .collect();
    groups.sort();
    DnsSettingsSpec {
        disabled_management_groups: groups,
    }
}

pub fn summarize_dns_settings_spec(spec: &DnsSettingsSpec) -> Vec<String> {
    vec![format!(
        "disabled_management_groups: {}",
        if spec.disabled_management_groups.is_empty() {
            "<none>".to_string()
        } else {
            spec.disabled_management_groups.join(",")
        }
    )]
}
