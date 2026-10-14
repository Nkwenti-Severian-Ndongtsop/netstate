#![allow(dead_code)]

use netstate::api::client::NetBirdClient;
use netstate::config::tool::{ManualChangesConfig, NetbirdConfig, ToolConfig};
use netstate::engine::kinds::{KIND_GROUP, KIND_POLICY};
use netstate::resources::group::Group;
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Build a client pointed at a wiremock server.
pub async fn client_for(base_url: &str) -> NetBirdClient {
    NetBirdClient::new(&NetbirdConfig {
        management_url: Some(base_url.to_string()),
        api_token: Some("test-token".to_string()),
    })
    .expect("client should build when a token is present")
}

/// Tool config with a single kind enabled.
pub fn tool(mode: &str) -> ToolConfig {
    ToolConfig {
        manual_changes: ManualChangesConfig {
            mode: mode.to_string(),
        },
        resources: vec![KIND_GROUP.to_string()],
        state_file: None,
        netbird: NetbirdConfig::default(),
        notifications: Default::default(),
    }
}

/// Tool config with only policies enabled.
pub fn policy_tool(mode: &str) -> ToolConfig {
    ToolConfig {
        manual_changes: ManualChangesConfig {
            mode: mode.to_string(),
        },
        resources: vec![KIND_POLICY.to_string()],
        state_file: None,
        netbird: NetbirdConfig::default(),
        notifications: Default::default(),
    }
}

/// Tool config with groups and policies enabled in review mode.
pub fn synced_tool() -> ToolConfig {
    ToolConfig {
        manual_changes: ManualChangesConfig {
            mode: "review".to_string(),
        },
        resources: vec![KIND_GROUP.to_string(), KIND_POLICY.to_string()],
        state_file: None,
        netbird: NetbirdConfig::default(),
        notifications: Default::default(),
    }
}

/// An empty declared group.
pub fn group(name: &str) -> Group {
    Group {
        name: name.to_string(),
        description: String::new(),
        peers: vec![],
        source_file: None,
    }
}

/// Stub the peers endpoint with no live peers.
pub async fn mock_no_peers(server: &MockServer) {
    Mock::given(method("GET"))
        .and(path("/api/peers"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(server)
        .await;
}

/// Stub groups with `admins` and `all-hosts` live.
pub async fn mock_groups_all(server: &MockServer) {
    Mock::given(method("GET"))
        .and(path("/api/groups"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            { "id": "admins-g", "name": "admins" },
            { "id": "all-g", "name": "all-hosts" }
        ])))
        .mount(server)
        .await;
}

/// A fully-reconciled org: every declared group and policy already exists
/// live with the exact declared spec.
pub async fn mock_synced_org(server: &MockServer) {
    mock_no_peers(server).await;
    Mock::given(method("GET"))
        .and(path("/api/groups"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            { "id": "all-g", "name": "all-hosts", "peers_count": 0 },
            { "id": "admins-g", "name": "admins", "peers_count": 0 }
        ])))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/policies"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {
                "id": "pol-1",
                "name": "allow-ssh",
                "description": "",
                "enabled": true,
                "rules": [
                    {
                        "id": "r1",
                        "name": "ssh",
                        "description": "",
                        "enabled": true,
                        "action": "accept",
                        "bidirectional": false,
                        "protocol": "all",
                        "ports": [],
                        "port_ranges": [],
                        "sources": [{ "id": "admins-g", "name": "admins" }],
                        "destinations": [{ "id": "all-g", "name": "all-hosts" }]
                    }
                ]
            }
        ])))
        .mount(server)
        .await;
}
