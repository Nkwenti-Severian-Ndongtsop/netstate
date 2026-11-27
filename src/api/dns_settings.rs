use serde::{Deserialize, Serialize};

use crate::api::client::NetBirdClient;
use crate::api::errors::ApiError;

/// The DNS settings payload itself (the PUT body and the inner GET object).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct DnsSettingsBody {
    #[serde(default)]
    pub disabled_management_groups: Vec<String>,
}

/// The GET endpoint wraps the settings in an `items` object; some deployments
/// return the flat object instead, so accept both shapes.
#[derive(Debug, Deserialize)]
struct DnsSettingsEnvelope {
    #[serde(default)]
    items: Option<DnsSettingsBody>,
    #[serde(default)]
    disabled_management_groups: Vec<String>,
}

impl NetBirdClient {
    /// Fetch account-level DNS settings.
    pub async fn get_dns_settings(&self) -> Result<DnsSettingsBody, ApiError> {
        let envelope: DnsSettingsEnvelope = self
            .get_json(
                "/api/dns/settings",
                crate::resources::KIND_DNS_SETTINGS,
                None,
            )
            .await?;
        Ok(envelope.items.unwrap_or(DnsSettingsBody {
            disabled_management_groups: envelope.disabled_management_groups,
        }))
    }

    /// Replace account-level DNS settings.
    pub async fn update_dns_settings(
        &self,
        settings: &DnsSettingsBody,
    ) -> Result<DnsSettingsBody, ApiError> {
        self.put_json(
            "/api/dns/settings",
            crate::resources::KIND_DNS_SETTINGS,
            None,
            settings,
        )
        .await
    }
}
