mod common;

use netstate::api::setup_keys::SetupKeyDto;
use netstate::config::server::ServerConfig;
use netstate::config::tool::{ManualChangesConfig, ToolConfig};
use netstate::engine::apply::apply;
use netstate::engine::diff::{classify_setup_keys, ResourceStatus};
use netstate::engine::kinds::KIND_SETUP_KEY;
use netstate::engine::state::{Decision, Entry, Ledger};
use netstate::resources::group::Group;
use netstate::resources::setup_key::{SetupKey, SetupKeyType};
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

fn key() -> SetupKey {
    SetupKey {
        name: "ci".to_string(),
        key_type: SetupKeyType::Reusable,
        expires_in: 2592000,
        auto_groups: vec!["prod".to_string()],
        usage_limit: 0,
        ephemeral: true,
        allow_extra_dns_labels: false,
        revoked: false,
        source_file: None,
    }
}

fn dto(name: &str, id: &str, revoked: bool) -> SetupKeyDto {
    SetupKeyDto {
        id: id.to_string(),
        name: name.to_string(),
        key_type: "reusable".to_string(),
        auto_groups: vec!["g1".to_string()],
        usage_limit: 0,
        ephemeral: true,
        allow_extra_dns_labels: false,
        revoked,
        valid: true,
        state: "valid".to_string(),
    }
}

fn maps() -> std::collections::HashMap<String, String> {
    [("g1".to_string(), "prod".to_string())]
        .into_iter()
        .collect()
}

fn server_config(setup_keys: Vec<SetupKey>) -> ServerConfig {
    ServerConfig {
        groups: vec![group()],
        peers: vec![],
        policies: vec![],
        posture_checks: vec![],
        networks: vec![],
        nameserver_groups: vec![],
        dns_settings: None,
        setup_keys,
    }
}

fn tool(mode: &str) -> ToolConfig {
    ToolConfig {
        resources: vec![KIND_SETUP_KEY.to_string()],
        manual_changes: ManualChangesConfig {
            mode: mode.to_string(),
        },
        ..ToolConfig::default()
    }
}

#[test]
fn classifies_setup_key_states() {
    let groups = maps();

    let in_sync = classify_setup_keys(
        &[key()],
        &[dto("ci", "sk1", false)],
        &groups,
        &Ledger::default(),
    );
    assert!(matches!(in_sync[0], ResourceStatus::InSync { .. }));

    let modified = classify_setup_keys(
        &[key()],
        &[dto("ci", "sk1", true)],
        &groups,
        &Ledger::default(),
    );
    assert!(matches!(modified[0], ResourceStatus::ManualModified { .. }));

    let mut ledger = Ledger::default();
    ledger.resources.insert(
        Ledger::key(KIND_SETUP_KEY, "ci"),
        Entry {
            applied_hash: Some("old".to_string()),
            ..Entry::new()
        },
    );
    let deleted = classify_setup_keys(&[key()], &[], &groups, &ledger);
    assert!(matches!(deleted[0], ResourceStatus::ManualDeleted { .. }));

    let rogue = classify_setup_keys(
        &[],
        &[dto("rogue", "sk9", false)],
        &groups,
        &Ledger::default(),
    );
    assert!(matches!(rogue[0], ResourceStatus::ManualNew { .. }));
}

async fn mock_reads(server: &MockServer, keys: serde_json::Value) {
    Mock::given(method("GET"))
        .and(path("/api/groups"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            { "id": "g1", "name": "prod" }
        ])))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/setup-keys"))
        .respond_with(ResponseTemplate::new(200).set_body_json(keys))
        .mount(server)
        .await;
}

#[tokio::test]
async fn creates_setup_key_without_persisting_the_secret() {
    let server = MockServer::start().await;
    mock_reads(&server, json!([])).await;
    Mock::given(method("POST"))
        .and(path("/api/setup-keys"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "sk1", "name": "ci", "type": "reusable",
            "auto_groups": ["g1"], "usage_limit": 0, "ephemeral": true,
            "allow_extra_dns_labels": false, "revoked": false,
            "valid": true, "state": "valid", "key": "SECRET-KEY"
        })))
        .expect(1)
        .mount(&server)
        .await;

    let client = common::client_for(&server.uri()).await;
    let mut ledger = Ledger::default();
    let report = apply(
        &client,
        &server_config(vec![key()]),
        &tool("review"),
        &mut ledger,
    )
    .await
    .unwrap();

    assert_eq!(report.added(), 1);
    assert_eq!(
        ledger
            .entry(&Ledger::key(KIND_SETUP_KEY, "ci"))
            .unwrap()
            .decision,
        Decision::Applied
    );
    assert!(
        !serde_json::to_string(&ledger)
            .unwrap()
            .contains("SECRET-KEY"),
        "the ledger must never contain the setup key secret"
    );

    let requests = server.received_requests().await.unwrap();
    let post = requests
        .iter()
        .find(|r| r.method.as_str() == "POST" && r.url.path() == "/api/setup-keys")
        .expect("POST setup key");
    let body: serde_json::Value = serde_json::from_slice(&post.body).unwrap();
    assert_eq!(body["auto_groups"], json!(["g1"]));
    assert_eq!(body["type"], json!("reusable"));
    assert_eq!(body["expires_in"], json!(2592000));
}

#[tokio::test]
async fn restores_revocation_and_groups_in_reject_mode() {
    let server = MockServer::start().await;
    mock_reads(
        &server,
        json!([{
            "id": "sk1", "name": "ci", "type": "reusable",
            "auto_groups": [], "usage_limit": 0, "ephemeral": true,
            "allow_extra_dns_labels": false, "revoked": true,
            "valid": false, "state": "revoked"
        }]),
    )
    .await;
    Mock::given(method("PUT"))
        .and(path("/api/setup-keys/sk1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "sk1", "name": "ci", "revoked": false, "auto_groups": ["g1"]
        })))
        .expect(1)
        .mount(&server)
        .await;

    let client = common::client_for(&server.uri()).await;
    let mut ledger = Ledger::default();
    let report = apply(
        &client,
        &server_config(vec![key()]),
        &tool("reject"),
        &mut ledger,
    )
    .await
    .unwrap();

    assert_eq!(report.added(), 1);
    assert_eq!(
        ledger
            .entry(&Ledger::key(KIND_SETUP_KEY, "ci"))
            .unwrap()
            .decision,
        Decision::Applied
    );
}

#[tokio::test]
async fn reject_mode_keeps_a_manual_setup_key() {
    let server = MockServer::start().await;
    mock_reads(
        &server,
        json!([{
            "id": "sk9", "name": "rogue", "type": "reusable",
            "auto_groups": [], "usage_limit": 0, "ephemeral": false,
            "allow_extra_dns_labels": false, "revoked": false,
            "valid": true, "state": "valid"
        }]),
    )
    .await;

    let client = common::client_for(&server.uri()).await;
    let mut ledger = Ledger::default();
    let report = apply(
        &client,
        &server_config(vec![]),
        &tool("reject"),
        &mut ledger,
    )
    .await
    .unwrap();

    assert_eq!(report.kept(), 1);
    assert_eq!(report.deleted(), 0);
}

#[tokio::test]
async fn discard_decision_deletes_a_manual_setup_key() {
    let server = MockServer::start().await;
    mock_reads(
        &server,
        json!([{
            "id": "sk9", "name": "rogue", "type": "reusable",
            "auto_groups": [], "usage_limit": 0, "ephemeral": false,
            "allow_extra_dns_labels": false, "revoked": false,
            "valid": true, "state": "valid"
        }]),
    )
    .await;
    Mock::given(method("DELETE"))
        .and(path("/api/setup-keys/sk9"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;

    let mut ledger = Ledger::default();
    let mut entry = Entry::new();
    entry.decision = Decision::Discard;
    ledger
        .resources
        .insert(Ledger::key(KIND_SETUP_KEY, "rogue"), entry);

    let client = common::client_for(&server.uri()).await;
    let report = apply(
        &client,
        &server_config(vec![]),
        &tool("review"),
        &mut ledger,
    )
    .await
    .unwrap();

    assert_eq!(report.deleted(), 1);
}
