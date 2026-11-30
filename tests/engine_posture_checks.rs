mod common;

use netstate::api::posture_checks::PostureCheckDto;
use netstate::config::server::ServerConfig;
use netstate::config::tool::ToolConfig;
use netstate::engine::apply::{apply, Change};
use netstate::engine::diff::classify_posture_checks;
use netstate::engine::kinds::{KIND_GROUP, KIND_POLICY, KIND_POSTURE_CHECK};
use netstate::engine::state::{Decision, Entry, Ledger, Origin};
use netstate::resources::group::Group;
use netstate::resources::policy::{Policy, PolicyAction, PolicyProtocol, Rule};
use netstate::resources::posture_check::{NbVersionCheck, PostureCheck, PostureChecks};
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn check(name: &str, min_version: &str) -> PostureCheck {
    PostureCheck {
        name: name.to_string(),
        description: format!("{name} devices"),
        checks: PostureChecks {
            nb_version_check: Some(NbVersionCheck {
                min_version: min_version.to_string(),
            }),
            ..PostureChecks::default()
        },
        source_file: None,
    }
}

fn dto(name: &str, min_version: &str) -> PostureCheckDto {
    PostureCheckDto {
        id: format!("{name}-id"),
        name: name.to_string(),
        description: format!("{name} devices"),
        checks: check(name, min_version).checks,
    }
}

fn group(name: &str) -> Group {
    Group {
        name: name.to_string(),
        description: String::new(),
        peers: vec![],
        source_file: None,
    }
}

fn policy() -> Policy {
    Policy {
        name: "allow-ssh".to_string(),
        description: String::new(),
        enabled: true,
        rules: vec![Rule {
            name: "ssh".to_string(),
            description: String::new(),
            enabled: true,
            action: PolicyAction::Accept,
            bidirectional: false,
            protocol: PolicyProtocol::Tcp,
            ports: vec!["22".to_string()],
            port_ranges: vec![],
            sources: vec!["admins".to_string()],
            destinations: vec!["admins".to_string()],
        }],
        source_posture_checks: vec!["corporate".to_string()],
        source_file: None,
    }
}

#[test]
fn classifies_posture_check_states() {
    let declared = vec![
        check("same", "0.28.0"),
        check("changed", "0.28.0"),
        check("new", "0.28.0"),
        check("deleted", "0.28.0"),
    ];
    let live = vec![
        dto("same", "0.28.0"),
        dto("changed", "0.29.0"),
        dto("rogue", "0.28.0"),
    ];

    let mut ledger = Ledger::default();
    ledger.resources.insert(
        Ledger::key(KIND_POSTURE_CHECK, "deleted"),
        Entry {
            applied_hash: Some("old".to_string()),
            decision: Decision::Applied,
            origin: Origin::Declared,
            ..Entry::new()
        },
    );

    let statuses = classify_posture_checks(&declared, &live, &ledger);
    let names: Vec<(&str, &str)> = statuses
        .iter()
        .map(|s| {
            (
                s.name(),
                match s {
                    netstate::engine::diff::ResourceStatus::InSync { .. } => "in_sync",
                    netstate::engine::diff::ResourceStatus::DeclaredNew { .. } => "declared_new",
                    netstate::engine::diff::ResourceStatus::ManualNew { .. } => "manual_new",
                    netstate::engine::diff::ResourceStatus::ManualModified { .. } => {
                        "manual_modified"
                    }
                    netstate::engine::diff::ResourceStatus::ManualDeleted { .. } => {
                        "manual_deleted"
                    }
                },
            )
        })
        .collect();

    assert_eq!(
        names,
        vec![
            ("same", "in_sync"),
            ("changed", "manual_modified"),
            ("new", "declared_new"),
            ("deleted", "manual_deleted"),
            ("rogue", "manual_new"),
        ]
    );
}

fn posture_tool() -> ToolConfig {
    ToolConfig {
        resources: vec![
            "group".to_string(),
            "posture_check".to_string(),
            "policy".to_string(),
        ],
        ..ToolConfig::default()
    }
}

#[tokio::test]
async fn creates_posture_check_and_resolves_policy_reference() {
    let server = MockServer::start().await;

    Mock::given(method("GET"))
        .and(path("/api/peers"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/groups"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/policies"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/posture-checks"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;

    Mock::given(method("POST"))
        .and(path("/api/posture-checks"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "pc-1",
            "name": "corporate",
            "description": "corporate devices",
            "checks": { "nb_version_check": { "min_version": "0.28.0" } }
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/groups"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "g-1",
            "name": "admins"
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/policies"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "p-1",
            "name": "allow-ssh",
            "description": "",
            "enabled": true,
            "source_posture_checks": ["pc-1"],
            "rules": []
        })))
        .mount(&server)
        .await;

    let client = common::client_for(&server.uri()).await;
    let config = ServerConfig {
        groups: vec![group("admins")],
        peers: vec![],
        policies: vec![policy()],
        posture_checks: vec![check("corporate", "0.28.0")],
        networks: vec![],
        nameserver_groups: vec![],
        dns_settings: None,
        setup_keys: vec![],
    };
    let mut ledger = Ledger::default();

    let report = apply(&client, &config, &posture_tool(), &mut ledger)
        .await
        .unwrap();

    assert_eq!(report.added(), 3, "posture check, group, and policy");
    assert!(report
        .changes()
        .iter()
        .any(|c| matches!(c, Change::Created { kind, .. } if *kind == KIND_POSTURE_CHECK)));
    assert!(report
        .changes()
        .iter()
        .any(|c| matches!(c, Change::Created { kind, .. } if *kind == KIND_GROUP)));
    assert!(report
        .changes()
        .iter()
        .any(|c| matches!(c, Change::Created { kind, .. } if *kind == KIND_POLICY)));

    let requests = server.received_requests().await.unwrap();
    let policy_post = requests
        .iter()
        .find(|r| r.method.as_str() == "POST" && r.url.path() == "/api/policies")
        .expect("policy POST");
    let body: serde_json::Value = serde_json::from_slice(&policy_post.body).unwrap();
    assert_eq!(body["source_posture_checks"], json!(["pc-1"]));
    assert_eq!(body["rules"][0]["sources"], json!(["g-1"]));
    assert_eq!(body["rules"][0]["destinations"], json!(["g-1"]));

    assert_eq!(
        ledger
            .entry(&Ledger::key(KIND_POSTURE_CHECK, "corporate"))
            .unwrap()
            .decision,
        Decision::Applied
    );
}

#[tokio::test]
async fn declared_posture_checks_require_posture_check_scope() {
    let client = common::client_for("http://127.0.0.1:1").await;
    let config = ServerConfig {
        groups: vec![],
        peers: vec![],
        policies: vec![],
        posture_checks: vec![check("corporate", "0.28.0")],
        networks: vec![],
        nameserver_groups: vec![],
        dns_settings: None,
        setup_keys: vec![],
    };
    let tool = ToolConfig {
        resources: vec!["group".to_string(), "policy".to_string()],
        ..ToolConfig::default()
    };
    let mut ledger = Ledger::default();

    let err = netstate::engine::scan(&client, &config, &tool, &mut ledger)
        .await
        .unwrap_err();
    assert!(
        err.to_string().contains("posture_check"),
        "error should explain the missing scope: {err}"
    );
}

#[tokio::test]
async fn policy_posture_reference_requires_posture_check_scope() {
    let client = common::client_for("http://127.0.0.1:1").await;
    let config = ServerConfig {
        groups: vec![group("admins")],
        peers: vec![],
        policies: vec![policy()],
        posture_checks: vec![check("corporate", "0.28.0")],
        networks: vec![],
        nameserver_groups: vec![],
        dns_settings: None,
        setup_keys: vec![],
    };
    let tool = ToolConfig {
        resources: vec!["group".to_string(), "policy".to_string()],
        ..ToolConfig::default()
    };
    let mut ledger = Ledger::default();

    let err = netstate::engine::scan(&client, &config, &tool, &mut ledger)
        .await
        .unwrap_err();
    assert!(
        err.to_string().contains("posture_check"),
        "error should explain the missing scope: {err}"
    );
}
