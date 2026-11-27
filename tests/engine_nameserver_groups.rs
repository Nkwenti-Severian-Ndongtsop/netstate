mod common;

use netstate::api::nameserver_groups::NameserverGroupDto;
use netstate::config::server::ServerConfig;
use netstate::config::tool::{ManualChangesConfig, ToolConfig};
use netstate::engine::apply::apply;
use netstate::engine::diff::{classify_nameserver_groups, ResourceStatus};
use netstate::engine::kinds::KIND_NAMESERVER_GROUP;
use netstate::engine::state::{Decision, Entry, Ledger};
use netstate::resources::group::Group;
use netstate::resources::nameserver_group::{Nameserver, NameserverGroup, NameserverType};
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

fn ns_group() -> NameserverGroup {
    NameserverGroup {
        name: "google".to_string(),
        description: "Google DNS".to_string(),
        nameservers: vec![Nameserver {
            ip: "8.8.8.8".to_string(),
            ns_type: NameserverType::Udp,
            port: 53,
        }],
        enabled: true,
        groups: vec!["prod".to_string()],
        primary: true,
        domains: vec![],
        search_domains_enabled: false,
        source_file: None,
    }
}

fn dto(description: &str, ip: &str) -> NameserverGroupDto {
    NameserverGroupDto {
        id: "nsg1".to_string(),
        name: "google".to_string(),
        description: description.to_string(),
        nameservers: vec![Nameserver {
            ip: ip.to_string(),
            ns_type: NameserverType::Udp,
            port: 53,
        }],
        enabled: true,
        groups: vec!["g1".to_string()],
        primary: true,
        domains: vec![],
        search_domains_enabled: false,
    }
}

fn maps() -> std::collections::HashMap<String, String> {
    [("g1".to_string(), "prod".to_string())]
        .into_iter()
        .collect()
}

fn server_config(nameserver_groups: Vec<NameserverGroup>) -> ServerConfig {
    ServerConfig {
        groups: vec![group()],
        peers: vec![],
        policies: vec![],
        posture_checks: vec![],
        networks: vec![],
        nameserver_groups,
        dns_settings: None,
        setup_keys: vec![],
    }
}

fn tool(mode: &str) -> ToolConfig {
    ToolConfig {
        resources: vec![KIND_NAMESERVER_GROUP.to_string()],
        manual_changes: ManualChangesConfig {
            mode: mode.to_string(),
        },
        ..ToolConfig::default()
    }
}

#[test]
fn classifies_nameserver_group_states() {
    let groups = maps();

    let in_sync = classify_nameserver_groups(
        &[ns_group()],
        &[dto("Google DNS", "8.8.8.8")],
        &groups,
        &Ledger::default(),
    );
    assert!(matches!(in_sync[0], ResourceStatus::InSync { .. }));

    let modified = classify_nameserver_groups(
        &[ns_group()],
        &[dto("drifted", "1.1.1.1")],
        &groups,
        &Ledger::default(),
    );
    assert!(matches!(modified[0], ResourceStatus::ManualModified { .. }));

    let mut ledger = Ledger::default();
    ledger.resources.insert(
        Ledger::key(KIND_NAMESERVER_GROUP, "google"),
        Entry {
            applied_hash: Some("old".to_string()),
            ..Entry::new()
        },
    );
    let deleted = classify_nameserver_groups(&[ns_group()], &[], &groups, &ledger);
    assert!(matches!(deleted[0], ResourceStatus::ManualDeleted { .. }));

    let rogue = classify_nameserver_groups(
        &[],
        &[dto("Google DNS", "8.8.8.8")],
        &groups,
        &Ledger::default(),
    );
    assert!(matches!(rogue[0], ResourceStatus::ManualNew { .. }));
}

async fn mock_reads(server: &MockServer, groups: serde_json::Value, ns_groups: serde_json::Value) {
    Mock::given(method("GET"))
        .and(path("/api/groups"))
        .respond_with(ResponseTemplate::new(200).set_body_json(groups))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/dns/nameservers"))
        .respond_with(ResponseTemplate::new(200).set_body_json(ns_groups))
        .mount(server)
        .await;
}

#[tokio::test]
async fn creates_nameserver_group_with_resolved_group_ids() {
    let server = MockServer::start().await;
    mock_reads(&server, json!([{ "id": "g1", "name": "prod" }]), json!([])).await;
    Mock::given(method("POST"))
        .and(path("/api/dns/nameservers"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "nsg1", "name": "google", "description": "Google DNS",
            "nameservers": [{ "ip": "8.8.8.8", "ns_type": "udp", "port": 53 }],
            "enabled": true, "groups": ["g1"], "primary": true,
            "domains": [], "search_domains_enabled": false
        })))
        .expect(1)
        .mount(&server)
        .await;

    let client = common::client_for(&server.uri()).await;
    let mut ledger = Ledger::default();
    let report = apply(
        &client,
        &server_config(vec![ns_group()]),
        &tool("review"),
        &mut ledger,
    )
    .await
    .unwrap();

    assert_eq!(report.added(), 1);
    assert_eq!(
        ledger
            .entry(&Ledger::key(KIND_NAMESERVER_GROUP, "google"))
            .unwrap()
            .decision,
        Decision::Applied
    );

    let requests = server.received_requests().await.unwrap();
    let post = requests
        .iter()
        .find(|r| r.method.as_str() == "POST" && r.url.path() == "/api/dns/nameservers")
        .expect("POST nameserver group");
    let body: serde_json::Value = serde_json::from_slice(&post.body).unwrap();
    assert_eq!(body["groups"], json!(["g1"]));
    assert_eq!(body["primary"], json!(true));
    assert_eq!(body["nameservers"][0]["ip"], json!("8.8.8.8"));
}

#[tokio::test]
async fn restores_drifted_nameserver_group_in_reject_mode() {
    let server = MockServer::start().await;
    mock_reads(
        &server,
        json!([{ "id": "g1", "name": "prod" }]),
        json!([{
            "id": "nsg1", "name": "google", "description": "drifted",
            "nameservers": [{ "ip": "1.1.1.1", "ns_type": "udp", "port": 53 }],
            "enabled": true, "groups": ["g1"], "primary": true,
            "domains": [], "search_domains_enabled": false
        }]),
    )
    .await;
    Mock::given(method("PUT"))
        .and(path("/api/dns/nameservers/nsg1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "nsg1", "name": "google", "description": "Google DNS",
            "nameservers": [{ "ip": "8.8.8.8", "ns_type": "udp", "port": 53 }],
            "enabled": true, "groups": ["g1"], "primary": true,
            "domains": [], "search_domains_enabled": false
        })))
        .expect(1)
        .mount(&server)
        .await;

    let client = common::client_for(&server.uri()).await;
    let mut ledger = Ledger::default();
    let report = apply(
        &client,
        &server_config(vec![ns_group()]),
        &tool("reject"),
        &mut ledger,
    )
    .await
    .unwrap();

    assert_eq!(report.added(), 1, "restore counts as added");
    assert_eq!(
        ledger
            .entry(&Ledger::key(KIND_NAMESERVER_GROUP, "google"))
            .unwrap()
            .decision,
        Decision::Applied
    );
}

#[tokio::test]
async fn reject_mode_keeps_a_manual_nameserver_group() {
    let server = MockServer::start().await;
    mock_reads(
        &server,
        json!([{ "id": "g1", "name": "prod" }]),
        json!([{
            "id": "nsg9", "name": "rogue", "description": "",
            "nameservers": [{ "ip": "9.9.9.9", "ns_type": "udp", "port": 53 }],
            "enabled": true, "groups": ["g1"], "primary": true,
            "domains": [], "search_domains_enabled": false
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
async fn discard_decision_deletes_a_manual_nameserver_group() {
    let server = MockServer::start().await;
    mock_reads(
        &server,
        json!([{ "id": "g1", "name": "prod" }]),
        json!([{
            "id": "nsg9", "name": "rogue", "description": "",
            "nameservers": [{ "ip": "9.9.9.9", "ns_type": "udp", "port": 53 }],
            "enabled": true, "groups": ["g1"], "primary": true,
            "domains": [], "search_domains_enabled": false
        }]),
    )
    .await;
    Mock::given(method("DELETE"))
        .and(path("/api/dns/nameservers/nsg9"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;

    let mut ledger = Ledger::default();
    let mut entry = Entry::new();
    entry.decision = Decision::Discard;
    ledger
        .resources
        .insert(Ledger::key(KIND_NAMESERVER_GROUP, "rogue"), entry);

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
