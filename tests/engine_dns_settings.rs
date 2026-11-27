mod common;

use netstate::api::dns_settings::DnsSettingsBody;
use netstate::config::server::ServerConfig;
use netstate::config::tool::{ManualChangesConfig, ToolConfig};
use netstate::engine::apply::apply;
use netstate::engine::diff::{classify_dns_settings, ResourceStatus};
use netstate::engine::kinds::KIND_DNS_SETTINGS;
use netstate::engine::state::{Decision, Entry, Ledger};
use netstate::resources::dns_settings::DnsSettings;
use netstate::resources::group::Group;
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn group() -> Group {
    Group {
        name: "prod".to_string(),
        description: String::new(),
        peers: vec![],
        source_file: None,
    }
}

fn settings() -> DnsSettings {
    DnsSettings {
        disabled_management_groups: vec!["prod".to_string()],
        source_file: None,
    }
}

fn body(ids: Vec<&str>) -> DnsSettingsBody {
    DnsSettingsBody {
        disabled_management_groups: ids.into_iter().map(ToString::to_string).collect(),
    }
}

fn maps() -> std::collections::HashMap<String, String> {
    [("g1".to_string(), "prod".to_string())]
        .into_iter()
        .collect()
}

fn server_config(dns_settings: Option<DnsSettings>) -> ServerConfig {
    ServerConfig {
        groups: vec![group()],
        peers: vec![],
        policies: vec![],
        posture_checks: vec![],
        networks: vec![],
        nameserver_groups: vec![],
        dns_settings,
        setup_keys: vec![],
    }
}

fn tool(mode: &str) -> ToolConfig {
    ToolConfig {
        resources: vec![KIND_DNS_SETTINGS.to_string()],
        manual_changes: ManualChangesConfig {
            mode: mode.to_string(),
        },
        ..ToolConfig::default()
    }
}

fn applied_ledger() -> Ledger {
    let mut ledger = Ledger::default();
    let mut entry = Entry::new();
    entry.applied_hash = Some("old".to_string());
    entry.decision = Decision::Applied;
    ledger
        .resources
        .insert(Ledger::key(KIND_DNS_SETTINGS, "default"), entry);
    ledger
}

#[test]
fn classifies_first_declaration_sync_and_drift() {
    let groups = maps();

    let first = classify_dns_settings(
        Some(&settings()),
        &body(vec![]),
        &groups,
        &Ledger::default(),
    );
    assert!(matches!(first[0], ResourceStatus::DeclaredNew { .. }));

    let synced = classify_dns_settings(
        Some(&settings()),
        &body(vec!["g1"]),
        &groups,
        &applied_ledger(),
    );
    assert!(matches!(synced[0], ResourceStatus::InSync { .. }));

    let drifted =
        classify_dns_settings(Some(&settings()), &body(vec![]), &groups, &applied_ledger());
    assert!(matches!(drifted[0], ResourceStatus::ManualModified { .. }));

    assert!(classify_dns_settings(None, &body(vec![]), &groups, &Ledger::default()).is_empty());
}

async fn mock_reads(server: &MockServer, live: serde_json::Value) {
    Mock::given(method("GET"))
        .and(path("/api/groups"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            { "id": "g1", "name": "prod" }
        ])))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/dns/settings"))
        .respond_with(ResponseTemplate::new(200).set_body_json(live))
        .mount(server)
        .await;
}

#[tokio::test]
async fn applies_first_dns_settings_declaration() {
    let server = MockServer::start().await;
    mock_reads(
        &server,
        json!({ "items": { "disabled_management_groups": [] } }),
    )
    .await;
    Mock::given(method("PUT"))
        .and(path("/api/dns/settings"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "disabled_management_groups": ["g1"]
        })))
        .expect(1)
        .mount(&server)
        .await;

    let client = common::client_for(&server.uri()).await;
    let mut ledger = Ledger::default();
    let report = apply(
        &client,
        &server_config(Some(settings())),
        &tool("review"),
        &mut ledger,
    )
    .await
    .unwrap();

    assert_eq!(report.added(), 1);
    assert_eq!(
        ledger
            .entry(&Ledger::key(KIND_DNS_SETTINGS, "default"))
            .unwrap()
            .decision,
        Decision::Applied
    );

    let requests = server.received_requests().await.unwrap();
    let put = requests
        .iter()
        .find(|r| r.method.as_str() == "PUT" && r.url.path() == "/api/dns/settings")
        .expect("PUT dns settings");
    let body: serde_json::Value = serde_json::from_slice(&put.body).unwrap();
    assert_eq!(body["disabled_management_groups"], json!(["g1"]));
}

#[tokio::test]
async fn review_mode_stages_drift_without_writing() {
    let server = MockServer::start().await;
    mock_reads(
        &server,
        json!({ "items": { "disabled_management_groups": [] } }),
    )
    .await;

    let client = common::client_for(&server.uri()).await;
    let mut ledger = applied_ledger();
    let report = apply(
        &client,
        &server_config(Some(settings())),
        &tool("review"),
        &mut ledger,
    )
    .await
    .unwrap();

    assert_eq!(report.pending(), 1);
    assert_eq!(report.added(), 0);
}

#[tokio::test]
async fn reject_mode_restores_drifted_dns_settings() {
    let server = MockServer::start().await;
    mock_reads(
        &server,
        json!({ "items": { "disabled_management_groups": [] } }),
    )
    .await;
    Mock::given(method("PUT"))
        .and(path("/api/dns/settings"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "disabled_management_groups": ["g1"]
        })))
        .expect(1)
        .mount(&server)
        .await;

    let client = common::client_for(&server.uri()).await;
    let mut ledger = applied_ledger();
    let report = apply(
        &client,
        &server_config(Some(settings())),
        &tool("reject"),
        &mut ledger,
    )
    .await
    .unwrap();

    assert_eq!(report.added(), 1);
}
