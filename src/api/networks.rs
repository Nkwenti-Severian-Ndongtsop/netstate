use serde::{Deserialize, Deserializer, Serialize};

use crate::api::client::NetBirdClient;
use crate::api::errors::ApiError;
use crate::api::policies::GroupRef;

/// Deserialize a possibly-null JSON array into a `Vec`.
fn de_vec_or_empty<'de, T, D>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Option::<Vec<T>>::deserialize(deserializer).map(Option::unwrap_or_default)
}

/// A network as returned by the NetBird management API.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct NetworkDto {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default, deserialize_with = "de_vec_or_empty")]
    pub routers: Vec<String>,
    #[serde(default, deserialize_with = "de_vec_or_empty")]
    pub resources: Vec<String>,
    #[serde(default, deserialize_with = "de_vec_or_empty")]
    pub policies: Vec<String>,
    #[serde(default)]
    pub routing_peers_count: i64,
}

/// A network address resource as returned by the API.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct NetworkResourceDto {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub address: String,
    #[serde(default)]
    pub enabled: bool,
    #[serde(default, deserialize_with = "de_vec_or_empty")]
    pub groups: Vec<GroupRef>,
}

/// A router as returned by the API.
///
/// `peer` and `peer_groups` are mutually exclusive per the API contract; only
/// one is expected to be populated.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct NetworkRouterDto {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub peer: Option<String>,
    #[serde(default, deserialize_with = "de_vec_or_empty")]
    pub peer_groups: Vec<String>,
    #[serde(default)]
    pub metric: u16,
    #[serde(default)]
    pub masquerade: bool,
    #[serde(default)]
    pub enabled: bool,
}

/// A network together with its nested resources and routers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LiveNetwork {
    pub network: NetworkDto,
    pub resources: Vec<NetworkResourceDto>,
    pub routers: Vec<NetworkRouterDto>,
}

/// Request payload for creating or updating a network.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NetworkRequest {
    pub name: String,
    #[serde(default)]
    pub description: String,
}

/// Request payload for a network resource. `groups` are group ids.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NetworkResourceRequest {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub address: String,
    pub enabled: bool,
    pub groups: Vec<String>,
}

/// Request payload for a network router. Exactly one of `peer` or
/// `peer_groups` should be set.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NetworkRouterRequest {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub peer: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub peer_groups: Vec<String>,
    pub metric: u16,
    pub masquerade: bool,
    pub enabled: bool,
}

impl NetBirdClient {
    /// Fetch all networks, then their resources and routers.
    ///
    /// The list endpoint only returns nested ids, so each network is expanded
    /// with two additional calls. Resources and routers for one network are
    /// fetched concurrently; networks themselves are expanded in order.
    pub async fn list_live_networks(&self) -> Result<Vec<LiveNetwork>, ApiError> {
        let networks = self.list_networks().await?;
        let mut live = Vec::with_capacity(networks.len());
        for network in networks {
            let (resources, routers) = tokio::try_join!(
                self.list_network_resources(&network.id),
                self.list_network_routers(&network.id),
            )?;
            live.push(LiveNetwork {
                network,
                resources,
                routers,
            });
        }
        Ok(live)
    }

    /// List all networks.
    pub async fn list_networks(&self) -> Result<Vec<NetworkDto>, ApiError> {
        self.get_json("/api/networks", crate::resources::KIND_NETWORK, None)
            .await
    }

    /// Create a network. Falls back to a name lookup if the create response
    /// cannot be parsed even though it succeeded server-side.
    pub async fn create_network(&self, request: &NetworkRequest) -> Result<NetworkDto, ApiError> {
        match self
            .post_json(
                "/api/networks",
                crate::resources::KIND_NETWORK,
                None,
                request,
            )
            .await
        {
            Ok(dto) => Ok(dto),
            Err(ApiError::ResponseParseError { url, details }) => {
                let networks = self.list_networks().await?;
                networks
                    .into_iter()
                    .find(|n| n.name == request.name)
                    .ok_or(ApiError::ResponseParseError { url, details })
            }
            Err(other) => Err(other),
        }
    }

    /// Replace a network by id.
    pub async fn update_network(
        &self,
        id: &str,
        request: &NetworkRequest,
    ) -> Result<NetworkDto, ApiError> {
        let path = format!("/api/networks/{id}");
        self.put_json(&path, crate::resources::KIND_NETWORK, Some(id), request)
            .await
    }

    /// Delete a network by id.
    pub async fn delete_network(&self, id: &str) -> Result<(), ApiError> {
        let path = format!("/api/networks/{id}");
        self.delete(&path, crate::resources::KIND_NETWORK, Some(id))
            .await
    }

    /// List a network's resources.
    pub async fn list_network_resources(
        &self,
        network_id: &str,
    ) -> Result<Vec<NetworkResourceDto>, ApiError> {
        let path = format!("/api/networks/{network_id}/resources");
        self.get_json(&path, crate::resources::KIND_NETWORK, Some(network_id))
            .await
    }

    /// Create a network resource.
    pub async fn create_network_resource(
        &self,
        network_id: &str,
        request: &NetworkResourceRequest,
    ) -> Result<NetworkResourceDto, ApiError> {
        let path = format!("/api/networks/{network_id}/resources");
        match self
            .post_json(
                &path,
                crate::resources::KIND_NETWORK,
                Some(network_id),
                request,
            )
            .await
        {
            Ok(dto) => Ok(dto),
            Err(ApiError::ResponseParseError { url, details }) => {
                let resources = self.list_network_resources(network_id).await?;
                resources
                    .into_iter()
                    .find(|r| r.name == request.name)
                    .ok_or(ApiError::ResponseParseError { url, details })
            }
            Err(other) => Err(other),
        }
    }

    /// Replace a network resource by id.
    pub async fn update_network_resource(
        &self,
        network_id: &str,
        resource_id: &str,
        request: &NetworkResourceRequest,
    ) -> Result<NetworkResourceDto, ApiError> {
        let path = format!("/api/networks/{network_id}/resources/{resource_id}");
        self.put_json(
            &path,
            crate::resources::KIND_NETWORK,
            Some(resource_id),
            request,
        )
        .await
    }

    /// Delete a network resource by id.
    pub async fn delete_network_resource(
        &self,
        network_id: &str,
        resource_id: &str,
    ) -> Result<(), ApiError> {
        let path = format!("/api/networks/{network_id}/resources/{resource_id}");
        self.delete(&path, crate::resources::KIND_NETWORK, Some(resource_id))
            .await
    }

    /// List a network's routers.
    pub async fn list_network_routers(
        &self,
        network_id: &str,
    ) -> Result<Vec<NetworkRouterDto>, ApiError> {
        let path = format!("/api/networks/{network_id}/routers");
        self.get_json(&path, crate::resources::KIND_NETWORK, Some(network_id))
            .await
    }

    /// Create a network router. Routers have no name, so a create whose
    /// response fails to parse is looked up by peer or peer-group identity.
    pub async fn create_network_router(
        &self,
        network_id: &str,
        request: &NetworkRouterRequest,
    ) -> Result<NetworkRouterDto, ApiError> {
        let path = format!("/api/networks/{network_id}/routers");
        match self
            .post_json(
                &path,
                crate::resources::KIND_NETWORK,
                Some(network_id),
                request,
            )
            .await
        {
            Ok(dto) => Ok(dto),
            Err(ApiError::ResponseParseError { url, details }) => {
                let routers = self.list_network_routers(network_id).await?;
                routers
                    .into_iter()
                    .find(|router| {
                        router.peer == request.peer && router.peer_groups == request.peer_groups
                    })
                    .ok_or(ApiError::ResponseParseError { url, details })
            }
            Err(other) => Err(other),
        }
    }

    /// Replace a network router by id.
    pub async fn update_network_router(
        &self,
        network_id: &str,
        router_id: &str,
        request: &NetworkRouterRequest,
    ) -> Result<NetworkRouterDto, ApiError> {
        let path = format!("/api/networks/{network_id}/routers/{router_id}");
        self.put_json(
            &path,
            crate::resources::KIND_NETWORK,
            Some(router_id),
            request,
        )
        .await
    }

    /// Delete a network router by id.
    pub async fn delete_network_router(
        &self,
        network_id: &str,
        router_id: &str,
    ) -> Result<(), ApiError> {
        let path = format!("/api/networks/{network_id}/routers/{router_id}");
        self.delete(&path, crate::resources::KIND_NETWORK, Some(router_id))
            .await
    }
}
