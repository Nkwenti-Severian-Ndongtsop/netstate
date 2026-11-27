mod common;

use netstate::config::server::ServerConfig;
use netstate::engine::apply::{apply, Change};
use netstate::engine::kinds::{KIND_GROUP, KIND_POLICY};
use netstate::engine::state::{Decision, Entry, Ledger, Origin};
use netstate::errors::NetstateError;
use netstate::resources::group::Group;
use netstate::resources::peer::Peer;
use netstate::resources::policy::{Policy, PolicyAction, PolicyProtocol, Rule};
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

async fn live_rogue() -> MockServer {
    let server = MockServer::start().await;
    common::mock_no_peers(&server).await;
    Mock::given(method("GET"))
        .and(path("/api/groups"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!([{ "id": "rogue-g", "name": "rogue" }])),
        )
        .mount(&server)
        .await;
    server
}

async fn expect_delete(server: &MockServer) {
    Mock::given(method("DELETE"))
        .and(path("/api/groups/rogue-g"))
        .respond_with(ResponseTemplate::new(204))
        .mount(server)
        .await;
}

fn declared_policy(name: &str, sources: &[&str]) -> Policy {
    Policy {
        name: name.to_string(),
        description: String::new(),
        enabled: true,
        rules: vec![Rule {
            name: "ssh".to_string(),
            description: String::new(),
            enabled: true,
            action: PolicyAction::Accept,
            bidirectional: false,
            protocol: PolicyProtocol::All,
            ports: vec![],
            port_ranges: vec![],
            sources: sources.iter().map(|s| s.to_string()).collect(),
            destinations: vec!["all-hosts".to_string()],
        }],
        source_file: None,
        source_posture_checks: vec![],
    }
}

fn empty_config() -> ServerConfig {
    ServerConfig {
        groups: vec![],
        peers: vec![],
        policies: vec![],
        posture_checks: vec![],
        networks: vec![],
        nameserver_groups: vec![],
        dns_settings: None,
        setup_keys: vec![],
    }
}

#[tokio::test]
async fn reject_mode_deletes_manual_new_group() {
    let server = live_rogue().await;
    expect_delete(&server).await;

    let client = common::client_for(&server.uri()).await;
    let config = empty_config();
    let mut ledger = Ledger::default();

    let report = apply(&client, &config, &common::tool("reject"), &mut ledger)
        .await
        .unwrap();

    assert_eq!(report.deleted(), 1);
    assert!(matches!(
        report.changes(),
        [Change::Deleted { kind, name }] if *kind == KIND_GROUP && name == "rogue"
    ));
    assert_eq!(
        ledger
            .entry(&Ledger::key("group", "rogue"))
            .unwrap()
            .decision,
        Decision::Discard
    );
}

#[tokio::test]
async fn review_mode_pending_skips_manual_new() {
    let server = live_rogue().await;

    let client = common::client_for(&server.uri()).await;
    let config = empty_config();
    let mut ledger = Ledger::default();

    let report = apply(&client, &config, &common::tool("review"), &mut ledger)
        .await
        .unwrap();

    assert_eq!(report.pending(), 1);
    assert!(matches!(
        report.changes(),
        [Change::SkippedPending { kind, name }] if *kind == KIND_GROUP && name == "rogue"
    ));
    let requests = server.received_requests().await.unwrap();
    let deletes: Vec<_> = requests
        .iter()
        .filter(|r| r.method.as_str() == "DELETE")
        .collect();
    assert!(
        deletes.is_empty(),
        "pending manual group must not be touched"
    );
}

#[tokio::test]
async fn keep_decision_leaves_manual_new_alone() {
    let server = live_rogue().await;

    let client = common::client_for(&server.uri()).await;
    let config = empty_config();
    let mut ledger = Ledger::default();
    ledger.resources.insert(
        Ledger::key("group", "rogue"),
        Entry {
            decision: Decision::Keep,
            ..Entry::new()
        },
    );

    let report = apply(&client, &config, &common::tool("review"), &mut ledger)
        .await
        .unwrap();

    assert_eq!(report.kept(), 1);
    assert!(matches!(
        report.changes(),
        [Change::KeptManual { kind, name }] if *kind == KIND_GROUP && name == "rogue"
    ));
}

#[tokio::test]
async fn discard_decision_deletes_on_apply() {
    let server = live_rogue().await;
    expect_delete(&server).await;

    let client = common::client_for(&server.uri()).await;
    let config = empty_config();
    let mut ledger = Ledger::default();
    ledger.resources.insert(
        Ledger::key("group", "rogue"),
        Entry {
            decision: Decision::Discard,
            ..Entry::new()
        },
    );

    let report = apply(&client, &config, &common::tool("review"), &mut ledger)
        .await
        .unwrap();

    assert_eq!(report.deleted(), 1);
}

#[tokio::test]
async fn manual_deleted_is_restored_after_discard() {
    let server = MockServer::start().await;
    common::mock_no_peers(&server).await;
    Mock::given(method("GET"))
        .and(path("/api/groups"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/groups"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "prod-g",
            "name": "prod"
        })))
        .mount(&server)
        .await;

    let config = ServerConfig {
        groups: vec![Group {
            name: "prod".into(),
            description: String::new(),
            peers: vec![],
            source_file: None,
        }],
        peers: vec![],
        policies: vec![],
        posture_checks: vec![],
        networks: vec![],
        nameserver_groups: vec![],
        dns_settings: None,
        setup_keys: vec![],
    };
    let mut ledger = Ledger::default();
    ledger.resources.insert(
        Ledger::key("group", "prod"),
        Entry {
            declared_hash: Some("h".into()),
            applied_hash: Some("h".into()),
            decision: Decision::Discard,
            origin: Origin::Declared,
            history: vec![],
        },
    );

    let client = common::client_for(&server.uri()).await;
    let report = apply(&client, &config, &common::tool("review"), &mut ledger)
        .await
        .unwrap();

    assert_eq!(report.added(), 1);
    assert!(matches!(
        report.changes(),
        [Change::Restored { kind, name }] if *kind == KIND_GROUP && name == "prod"
    ));
    assert_eq!(
        ledger
            .entry(&Ledger::key("group", "prod"))
            .unwrap()
            .decision,
        Decision::Applied
    );
}

#[tokio::test]
async fn reject_mode_never_auto_deletes_manual_policy() {
    let server = MockServer::start().await;
    common::mock_groups_all(&server).await;
    Mock::given(method("GET"))
        .and(path("/api/policies"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {
                "id": "default-pol",
                "name": "Dashboard Default",
                "description": "",
                "enabled": true,
                "rules": []
            }
        ])))
        .mount(&server)
        .await;

    let config = empty_config();
    let mut ledger = Ledger::default();
    let client = common::client_for(&server.uri()).await;

    let report = apply(
        &client,
        &config,
        &common::policy_tool("reject"),
        &mut ledger,
    )
    .await
    .unwrap();
    assert_eq!(report.kept(), 1);
    assert_eq!(report.deleted(), 0);

    let requests = server.received_requests().await.unwrap();
    assert!(
        requests.iter().all(|r| r.method.as_str() != "DELETE"),
        "no policy may ever be auto-deleted in reject mode"
    );
}

#[tokio::test]
async fn discarded_membership_drift_restores_declared_members() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/groups"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            { "id": "prod-g", "name": "prod" }
        ])))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/peers"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {
                "id": "p1",
                "name": "web-01",
                "groups": [{ "id": "prod-g", "name": "prod" }]
            },
            {
                "id": "p2",
                "name": "db-01",
                "groups": [{ "id": "prod-g", "name": "prod" }]
            }
        ])))
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path("/api/groups/prod-g"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({ "id": "prod-g", "name": "prod" })),
        )
        .mount(&server)
        .await;

    let config = ServerConfig {
        groups: vec![Group {
            name: "prod".into(),
            description: String::new(),
            peers: vec!["web-01".into()],
            source_file: None,
        }],
        peers: vec![Peer {
            name: "web-01".into(),
            description: String::new(),
            source_file: None,
        }],
        policies: vec![],
        posture_checks: vec![],
        networks: vec![],
        nameserver_groups: vec![],
        dns_settings: None,
        setup_keys: vec![],
    };
    let mut ledger = Ledger::default();
    ledger.resources.insert(
        Ledger::key("group", "prod"),
        Entry {
            decision: Decision::Discard,
            origin: Origin::Manual,
            ..Entry::new()
        },
    );

    let client = common::client_for(&server.uri()).await;
    let report = apply(&client, &config, &common::tool("review"), &mut ledger)
        .await
        .unwrap();

    assert_eq!(report.added(), 1);
    assert!(matches!(
        report.changes(),
        [Change::Restored { kind, name }] if *kind == KIND_GROUP && name == "prod"
    ));

    let requests = server.received_requests().await.unwrap();
    let put = requests
        .iter()
        .find(|r| r.method.as_str() == "PUT")
        .expect("PUT issued to restore membership");
    let body: serde_json::Value = serde_json::from_slice(&put.body).unwrap();
    assert_eq!(body["name"], "prod");
    assert_eq!(
        body["peers"],
        json!(["p1"]),
        "only declared member web-01 kept"
    );

    let entry = ledger.entry(&Ledger::key("group", "prod")).unwrap();
    assert_eq!(entry.decision, Decision::Applied);
    assert!(entry.applied_hash.is_some(), "applied hash recorded");
}

#[tokio::test]
async fn missing_declared_peer_fails_before_apply() {
    let server = MockServer::start().await;
    common::mock_no_peers(&server).await;
    Mock::given(method("GET"))
        .and(path("/api/groups"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;

    let config = ServerConfig {
        groups: vec![],
        peers: vec![Peer {
            name: "no-such-peer".into(),
            description: String::new(),
            source_file: None,
        }],
        policies: vec![],
        posture_checks: vec![],
        networks: vec![],
        nameserver_groups: vec![],
        dns_settings: None,
        setup_keys: vec![],
    };
    let mut ledger = Ledger::default();
    let client = common::client_for(&server.uri()).await;

    let err = apply(&client, &config, &common::tool("review"), &mut ledger)
        .await
        .unwrap_err();
    assert!(matches!(err, NetstateError::Unreconcilable(_)));
}

#[tokio::test]
async fn declared_policy_is_created_with_resolved_group_ids() {
    let server = MockServer::start().await;
    common::mock_groups_all(&server).await;
    Mock::given(method("GET"))
        .and(path("/api/policies"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/policies"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "pol-1",
            "name": "allow-ssh"
        })))
        .mount(&server)
        .await;

    let config = ServerConfig {
        groups: vec![common::group("admins"), common::group("all-hosts")],
        peers: vec![],
        policies: vec![declared_policy("allow-ssh", &["admins"])],
        posture_checks: vec![],
        networks: vec![],
        nameserver_groups: vec![],
        dns_settings: None,
        setup_keys: vec![],
    };
    let mut ledger = Ledger::default();
    let client = common::client_for(&server.uri()).await;

    let report = apply(
        &client,
        &config,
        &common::policy_tool("review"),
        &mut ledger,
    )
    .await
    .unwrap();

    assert_eq!(report.added(), 1);
    let requests = server.received_requests().await.unwrap();
    let post = requests
        .iter()
        .find(|r| r.method.as_str() == "POST")
        .expect("POST issued to create policy");
    let body: serde_json::Value = serde_json::from_slice(&post.body).unwrap();
    assert_eq!(body["name"], "allow-ssh");
    assert_eq!(
        body["rules"][0]["sources"],
        json!(["admins-g"]),
        "declared source group name resolved to live id"
    );
    assert_eq!(body["rules"][0]["destinations"], json!(["all-g"]));

    let entry = ledger.entry(&Ledger::key("policy", "allow-ssh")).unwrap();
    assert_eq!(entry.decision, Decision::Applied);
    assert!(entry.applied_hash.is_some());
}

#[tokio::test]
async fn policy_created_after_group_created_in_same_run() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/groups"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            { "id": "all-g", "name": "all-hosts" }
        ])))
        .mount(&server)
        .await;
    common::mock_no_peers(&server).await;
    Mock::given(method("GET"))
        .and(path("/api/policies"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/groups"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "admins-g",
            "name": "admins"
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/policies"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "pol-1",
            "name": "allow-ssh"
        })))
        .mount(&server)
        .await;

    let config = ServerConfig {
        groups: vec![common::group("admins"), common::group("all-hosts")],
        peers: vec![],
        policies: vec![declared_policy("allow-ssh", &["admins"])],
        posture_checks: vec![],
        networks: vec![],
        nameserver_groups: vec![],
        dns_settings: None,
        setup_keys: vec![],
    };
    let mut ledger = Ledger::default();
    let client = common::client_for(&server.uri()).await;

    let tool = netstate::config::tool::ToolConfig {
        manual_changes: netstate::config::tool::ManualChangesConfig {
            mode: "review".to_string(),
        },
        resources: vec![KIND_GROUP.to_string(), KIND_POLICY.to_string()],
        state_file: None,
        netbird: netstate::config::tool::NetbirdConfig::default(),
        notifications: Default::default(),
    };

    let report = apply(&client, &config, &tool, &mut ledger).await.unwrap();
    assert_eq!(report.added(), 2, "group + policy created");

    let requests = server.received_requests().await.unwrap();
    let posts: Vec<_> = requests
        .iter()
        .filter(|r| r.method.as_str() == "POST")
        .collect();
    assert_eq!(posts.len(), 2, "two POSTs: group then policy");
    let group_post = posts
        .iter()
        .position(|r| r.url.path() == "/api/groups")
        .expect("group POST");
    let policy_post = posts
        .iter()
        .position(|r| r.url.path() == "/api/policies")
        .expect("policy POST");
    assert!(
        group_post < policy_post,
        "group must be created before the policy that references it"
    );
    let body: serde_json::Value = serde_json::from_slice(&posts[policy_post].body).unwrap();
    assert_eq!(
        body["rules"][0]["sources"],
        json!(["admins-g"]),
        "recently created group resolved for policy"
    );
}

#[tokio::test]
async fn discarded_policy_drift_is_restored_with_put() {
    let server = MockServer::start().await;
    common::mock_groups_all(&server).await;
    Mock::given(method("GET"))
        .and(path("/api/policies"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {
                "id": "pol-1",
                "name": "allow-ssh",
                "description": "",
                "enabled": false,
                "rules": [
                    {
                        "id": "r1",
                        "name": "ssh",
                        "description": "",
                        "enabled": false,
                        "action": "accept",
                        "bidirectional": false,
                        "protocol": "tcp",
                        "ports": ["22"],
                        "port_ranges": [],
                        "sources": [{ "id": "admins-g", "name": "admins" }],
                        "destinations": [{ "id": "all-g", "name": "all-hosts" }]
                    }
                ]
            }
        ])))
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path("/api/policies/pol-1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "pol-1",
            "name": "allow-ssh"
        })))
        .mount(&server)
        .await;

    let config = ServerConfig {
        groups: vec![common::group("admins"), common::group("all-hosts")],
        peers: vec![],
        policies: vec![declared_policy("allow-ssh", &["admins"])],
        posture_checks: vec![],
        networks: vec![],
        nameserver_groups: vec![],
        dns_settings: None,
        setup_keys: vec![],
    };
    let mut ledger = Ledger::default();
    ledger.resources.insert(
        Ledger::key("policy", "allow-ssh"),
        Entry {
            decision: Decision::Discard,
            ..Entry::new()
        },
    );

    let client = common::client_for(&server.uri()).await;
    let report = apply(
        &client,
        &config,
        &common::policy_tool("review"),
        &mut ledger,
    )
    .await
    .unwrap();

    assert_eq!(report.added(), 1);
    let requests = server.received_requests().await.unwrap();
    let put = requests
        .iter()
        .find(|r| r.method.as_str() == "PUT")
        .expect("PUT issued to restore policy");
    let body: serde_json::Value = serde_json::from_slice(&put.body).unwrap();
    assert_eq!(body["enabled"], true);
    assert_eq!(body["rules"][0]["enabled"], true);

    let entry = ledger.entry(&Ledger::key("policy", "allow-ssh")).unwrap();
    assert_eq!(entry.decision, Decision::Applied);
}

#[tokio::test]
async fn already_reconciled_apply_makes_no_writes() {
    let server = MockServer::start().await;
    common::mock_synced_org(&server).await;

    let config = ServerConfig {
        groups: vec![common::group("admins"), common::group("all-hosts")],
        peers: vec![],
        policies: vec![declared_policy("allow-ssh", &["admins"])],
        posture_checks: vec![],
        networks: vec![],
        nameserver_groups: vec![],
        dns_settings: None,
        setup_keys: vec![],
    };
    let mut ledger = Ledger::default();
    let client = common::client_for(&server.uri()).await;

    let report = apply(&client, &config, &common::synced_tool(), &mut ledger)
        .await
        .unwrap();

    assert_eq!(report.added(), 0);
    assert_eq!(report.deleted(), 0);
    assert_eq!(
        report.changes().len(),
        3,
        "two groups + one policy all in sync"
    );
    let requests = server.received_requests().await.unwrap();
    assert!(
        requests.iter().all(|r| r.method.as_str() == "GET"),
        "no writes issued for an already-synced org: {:?}",
        requests
            .iter()
            .map(|r| r.method.as_str())
            .collect::<Vec<_>>()
    );
}

#[tokio::test]
async fn second_apply_after_create_is_a_no_op() {
    let server = MockServer::start().await;
    common::mock_no_peers(&server).await;
    Mock::given(method("GET"))
        .and(path("/api/groups"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/policies"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .up_to_n_times(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/groups"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "admins-g",
            "name": "admins"
        })))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/policies"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "pol-1",
            "name": "allow-ssh"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/groups"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            { "id": "all-g", "name": "all-hosts", "peers_count": 0 },
            { "id": "admins-g", "name": "admins", "peers_count": 0 }
        ])))
        .mount(&server)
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
        .mount(&server)
        .await;

    let config = ServerConfig {
        groups: vec![common::group("admins"), common::group("all-hosts")],
        peers: vec![],
        policies: vec![declared_policy("allow-ssh", &["admins"])],
        posture_checks: vec![],
        networks: vec![],
        nameserver_groups: vec![],
        dns_settings: None,
        setup_keys: vec![],
    };
    let mut ledger = Ledger::default();
    let client = common::client_for(&server.uri()).await;

    let first = apply(&client, &config, &common::synced_tool(), &mut ledger)
        .await
        .unwrap();
    assert_eq!(first.added(), 3, "run 1 creates both groups + the policy");

    let after_first = server.received_requests().await.unwrap().len();

    let second = apply(&client, &config, &common::synced_tool(), &mut ledger)
        .await
        .unwrap();
    assert_eq!(second.added(), 0);
    assert_eq!(second.deleted(), 0);
    assert_eq!(
        second.changes().len(),
        3,
        "run 2 finds everything already in sync"
    );

    let all = server.received_requests().await.unwrap();
    let run2 = &all[after_first..];
    assert_eq!(
        run2.len(),
        3,
        "run 2 only scans groups, peers, and policies"
    );
    assert!(
        run2.iter().all(|r| r.method.as_str() == "GET"),
        "run 2 must not write anything"
    );
}

#[tokio::test]
async fn many_group_creates_batch_in_one_pass() {
    let server = MockServer::start().await;
    common::mock_no_peers(&server).await;
    Mock::given(method("GET"))
        .and(path("/api/groups"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;
    for n in 0..4 {
        Mock::given(method("POST"))
            .and(path("/api/groups"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "id": format!("g-{n}"),
                "name": format!("app-{n}")
            })))
            .mount(&server)
            .await;
    }

    let config = ServerConfig {
        groups: (0..4).map(|n| common::group(&format!("app-{n}"))).collect(),
        peers: vec![],
        policies: vec![],
        posture_checks: vec![],
        networks: vec![],
        nameserver_groups: vec![],
        dns_settings: None,
        setup_keys: vec![],
    };
    let mut ledger = Ledger::default();
    let client = common::client_for(&server.uri()).await;

    let report = apply(&client, &config, &common::tool("review"), &mut ledger)
        .await
        .unwrap();

    assert_eq!(report.added(), 4, "all four groups created in one pass");
    report
        .changes()
        .iter()
        .for_each(|c| assert!(matches!(c, Change::Created { kind, .. } if *kind == KIND_GROUP)));
}

#[tokio::test]
async fn writes_stay_within_concurrency_cap() {
    let server = MockServer::start().await;
    common::mock_no_peers(&server).await;
    Mock::given(method("GET"))
        .and(path("/api/groups"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;
    for n in 0..16 {
        Mock::given(method("POST"))
            .and(path("/api/groups"))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_delay(std::time::Duration::from_millis(5))
                    .set_body_json(json!({ "id": format!("g-{n}"), "name": format!("app-{n}") })),
            )
            .mount(&server)
            .await;
    }

    let config = ServerConfig {
        groups: (0..16)
            .map(|n| common::group(&format!("app-{n}")))
            .collect(),
        peers: vec![],
        policies: vec![],
        posture_checks: vec![],
        networks: vec![],
        nameserver_groups: vec![],
        dns_settings: None,
        setup_keys: vec![],
    };
    let mut ledger = Ledger::default();
    let client = common::client_for(&server.uri()).await;

    let report = apply(&client, &config, &common::tool("review"), &mut ledger)
        .await
        .unwrap();
    assert_eq!(report.added(), 16, "every group created under the cap");
    assert_eq!(
        ledger.resources.len(),
        16,
        "every created group recorded as applied"
    );
}

#[tokio::test]
async fn duplicate_peer_names_fail_fast_as_unreconcilable() {
    let server = MockServer::start().await;
    // Two live peers share the name "dup" — NetBird allows this, but netstate
    // identifies peers by name, so membership for "dup" is ambiguous.
    Mock::given(method("GET"))
        .and(path("/api/peers"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            { "id": "p1", "name": "dup", "groups": [] },
            { "id": "p2", "name": "dup", "groups": [] }
        ])))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/groups"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;

    let client = common::client_for(&server.uri()).await;
    let config = ServerConfig {
        groups: vec![common::group("prod")],
        peers: vec![Peer {
            name: "dup".to_string(),
            description: String::new(),
            source_file: None,
        }],
        policies: vec![],
        posture_checks: vec![],
        networks: vec![],
        nameserver_groups: vec![],
        dns_settings: None,
        setup_keys: vec![],
    };
    let mut ledger = Ledger::default();

    let err = apply(&client, &config, &common::tool("review"), &mut ledger)
        .await
        .unwrap_err();
    assert!(matches!(err, NetstateError::Unreconcilable(_)));
    assert!(err.to_string().contains("ambiguous"));
}

#[tokio::test]
async fn apply_reports_new_pending_only_on_first_run() {
    let server = live_rogue().await;
    // No write is expected: the manual-new group is skipped pending review.
    let client = common::client_for(&server.uri()).await;
    let config = empty_config();
    let mut ledger = Ledger::default();

    // First apply: the rogue group is newly staged as pending.
    let report = apply(&client, &config, &common::tool("review"), &mut ledger)
        .await
        .unwrap();
    assert_eq!(report.pending(), 1);
    assert_eq!(
        report.new_pending().len(),
        1,
        "first run reports the new pending change"
    );
    assert_eq!(report.new_pending()[0].name, "rogue");

    // Second apply with the same drift, still unresolved: not re-reported —
    // the notification dedup lives here.
    let report = apply(&client, &config, &common::tool("review"), &mut ledger)
        .await
        .unwrap();
    assert_eq!(report.pending(), 1);
    assert!(
        report.new_pending().is_empty(),
        "same pending drift must not re-notify"
    );
}
