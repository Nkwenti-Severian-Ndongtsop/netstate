use serde::Deserialize;

use crate::api::client::NetBirdClient;
use crate::api::errors::ApiError;

/// A group reference as nested inside a peer response.
///
/// Only `name` is needed for membership reconciliation; the rest of the
/// group object is ignored by serde.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PeerGroupRef {
    pub id: String,
    pub name: String,
}

/// A peer as returned by the NetBird management API.
///
/// Only the fields netstate relies on are modeled; unknown fields in the API
/// response are ignored by serde, so additions upstream won't break the parse.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct PeerDto {
    pub id: String,
    pub name: String,
    /// The groups this peer currently belongs to.
    #[serde(default)]
    pub groups: Vec<PeerGroupRef>,
}

impl NetBirdClient {
    /// Fetch all peers in the organization.
    ///
    /// v0.3 only reads peers — peers are never created, moved, or deleted by
    /// netstate. Membership is reconciled by writing each declared group's
    /// peer list via the group API.
    pub async fn list_peers(&self) -> Result<Vec<PeerDto>, ApiError> {
        self.get_json("/api/peers", "peer", None).await
    }
}
