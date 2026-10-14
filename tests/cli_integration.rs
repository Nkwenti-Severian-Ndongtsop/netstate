//! End-to-end CLI tests: run the real `netstate` binary against a wiremock
//! server and assert on stdout, stderr, and exit codes.
//!
//! These cover the machine-readable `--json` output, the `--fail-on-pending`
//! exit code, and the human-readable output of each command — the surface a
//! CI pipeline or a user actually sees.

use std::path::Path;
use std::process::Command;

use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

/// Path to the compiled `netstate` binary, provided by cargo for integration
/// tests.
fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_netstate")
}

fn write(dir: &Path, name: &str, content: &str) {
    std::fs::write(dir.join(name), content).unwrap();
}

/// Run the binary in `dir` with `args`, returning (stdout, stderr, exit code).
fn run(args: &[&str], dir: &Path) -> (String, String, i32) {
    let out = Command::new(bin())
        .args(args)
        .current_dir(dir)
        .output()
        .expect("netstate binary runs");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        out.status.code().unwrap_or(-1),
    )
}

/// Tool config pointing at a wiremock server, with a token baked in.
fn tool_config(uri: &str) -> String {
    serde_json::to_string(&json!({
        "manualChanges": { "mode": "review" },
        "resources": ["group", "policy"],
        "stateFile": "state.json",
        "netbird": { "managementUrl": uri, "apiToken": "test-token" }
    }))
    .unwrap()
}

fn empty_server_yaml() -> &'static str {
    "groups: []\npeers: []\npolicies: []\n"
}

/// A temp working dir pre-populated with a tool config and empty server YAML.
fn setup(uri: &str) -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "netstate.config.json", &tool_config(uri));
    write(dir.path(), "server.yaml", empty_server_yaml());
    dir
}

/// Mock a live org with one manual-only group (`rogue`) and no peers/policies.
async fn mock_org_with_rogue_group(server: &MockServer) {
    Mock::given(method("GET"))
        .and(path("/api/peers"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/groups"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!([{ "id": "rogue-g", "name": "rogue" }])),
        )
        .mount(server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/policies"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(server)
        .await;
}

#[tokio::test]
async fn ping_succeeds_when_api_reachable() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/networks"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([])))
        .mount(&server)
        .await;

    let dir = setup(&server.uri());
    let (stdout, _stderr, code) = run(&["ping"], dir.path());

    assert_eq!(code, 0);
    assert!(stdout.contains("connected"), "stdout: {stdout}");
}

#[tokio::test]
async fn ping_fails_with_clear_error_on_bad_token() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/networks"))
        .respond_with(
            ResponseTemplate::new(401)
                .set_body_json(json!({ "message": "token invalid", "code": 401 })),
        )
        .mount(&server)
        .await;

    let dir = setup(&server.uri());
    let (stdout, stderr, code) = run(&["ping"], dir.path());

    assert_eq!(code, 1);
    assert!(
        !stdout.contains("connected"),
        "stdout should not claim success: {stdout}"
    );
    assert!(
        stderr.contains("authentication failed") && stderr.contains("token invalid"),
        "stderr: {stderr}"
    );
}

#[tokio::test]
async fn validate_passes_on_valid_config() {
    let dir = tempfile::tempdir().unwrap();
    write(dir.path(), "server.yaml", empty_server_yaml());
    let (stdout, _stderr, code) = run(&["validate"], dir.path());
    assert_eq!(code, 0);
    assert!(stdout.contains("Validation passed"), "stdout: {stdout}");
}

#[tokio::test]
async fn plan_json_is_pure_json_on_stdout() {
    let server = MockServer::start().await;
    mock_org_with_rogue_group(&server).await;

    let dir = setup(&server.uri());
    let (stdout, _stderr, code) = run(&["plan", "--json"], dir.path());

    assert_eq!(code, 0);
    let doc: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is valid JSON");
    assert_eq!(doc["analyzed"], 1);
    assert_eq!(doc["pending"], 1);
    assert_eq!(doc["resources"][0]["kind"], "group");
    assert_eq!(doc["resources"][0]["name"], "rogue");
    assert_eq!(doc["resources"][0]["status"], "manual_new");
    assert_eq!(doc["resources"][0]["decision"], "pending");
}

#[tokio::test]
async fn apply_fail_on_pending_exits_2() {
    let server = MockServer::start().await;
    mock_org_with_rogue_group(&server).await;

    let dir = setup(&server.uri());
    let (stdout, stderr, code) = run(&["apply", "--json", "--fail-on-pending"], dir.path());

    // The manual-new group is pending review, so the CI gate must trip.
    assert_eq!(code, 2, "stderr: {stderr}");
    let doc: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is valid JSON");
    assert_eq!(doc["summary"]["pending"], 1);
    assert!(stderr.contains("still pending review"), "stderr: {stderr}");
}

#[tokio::test]
async fn apply_clean_org_exits_0() {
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

    let dir = setup(&server.uri());
    let (stdout, _stderr, code) = run(&["apply", "--json", "--fail-on-pending"], dir.path());

    assert_eq!(code, 0);
    let doc: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is valid JSON");
    assert_eq!(doc["summary"]["pending"], 0);
}

#[tokio::test]
async fn history_lists_staged_manual_changes() {
    let server = MockServer::start().await;
    mock_org_with_rogue_group(&server).await;

    let dir = setup(&server.uri());
    // plan stages the manual-new group as pending in the ledger.
    let (_, _, code) = run(&["plan"], dir.path());
    assert_eq!(code, 0);

    let (stdout, _stderr, code) = run(&["history"], dir.path());
    assert_eq!(code, 0);
    assert!(stdout.contains("group/rogue"), "stdout: {stdout}");
    assert!(stdout.contains("manual"), "stdout: {stdout}");
    assert!(stdout.contains("pending"), "stdout: {stdout}");
}

#[tokio::test]
async fn review_lists_pending_then_resolves() {
    let server = MockServer::start().await;
    mock_org_with_rogue_group(&server).await;

    let dir = setup(&server.uri());
    let (_, _, _) = run(&["plan"], dir.path());

    // Listing pending shows the rogue group.
    let (stdout, _stderr, code) = run(&["review"], dir.path());
    assert_eq!(code, 0);
    assert!(stdout.contains("group/rogue"), "stdout: {stdout}");

    // Resolve it with --keep.
    let (stdout, _stderr, code) = run(&["review", "--keep", "rogue"], dir.path());
    assert_eq!(code, 0);
    assert!(stdout.contains("1 resolved"), "stdout: {stdout}");
}

/// Tool config with a Discord webhook pointing at a (mock) server.
fn tool_config_with_webhook(uri: &str, webhook: &str) -> String {
    serde_json::to_string(&json!({
        "manualChanges": { "mode": "review" },
        "resources": ["group", "policy"],
        "stateFile": "state.json",
        "netbird": { "managementUrl": uri, "apiToken": "test-token" },
        "notifications": { "discord": { "webhookUrl": webhook } }
    }))
    .unwrap()
}

#[tokio::test]
async fn apply_notifies_discord_once_on_new_pending_change() {
    let netbird = MockServer::start().await;
    mock_org_with_rogue_group(&netbird).await;

    // A mock Discord webhook: any POST succeeds with 204.
    let discord_server = MockServer::start().await;
    Mock::given(method("POST"))
        .respond_with(ResponseTemplate::new(204))
        .mount(&discord_server)
        .await;

    let dir = tempfile::tempdir().unwrap();
    write(
        dir.path(),
        "netstate.config.json",
        &tool_config_with_webhook(&netbird.uri(), &discord_server.uri()),
    );
    write(dir.path(), "server.yaml", empty_server_yaml());

    // First apply stages the manual-new group as pending → notification.
    let (stdout, _stderr, code) = run(&["apply", "--json"], dir.path());
    assert_eq!(code, 0, "stderr: {_stderr}");
    let doc: serde_json::Value = serde_json::from_str(&stdout).expect("stdout is valid JSON");
    assert_eq!(doc["summary"]["pending"], 1);

    let received = discord_server.received_requests().await.unwrap();
    assert_eq!(
        received.len(),
        1,
        "one notification for the new pending change"
    );
    let body: serde_json::Value = serde_json::from_slice(&received[0].body).unwrap();
    let content = body["content"].as_str().unwrap_or_default();
    assert!(content.contains("new manual change"), "content: {content}");
    assert!(content.contains("rogue"), "content: {content}");

    // Second apply: same drift, still pending → no duplicate notification.
    let (_, _, code) = run(&["apply", "--json"], dir.path());
    assert_eq!(code, 0);
    let received = discord_server.received_requests().await.unwrap();
    assert_eq!(
        received.len(),
        1,
        "no spam on re-runs of the same pending change"
    );
}

#[tokio::test]
async fn apply_without_webhook_skips_notification() {
    let netbird = MockServer::start().await;
    mock_org_with_rogue_group(&netbird).await;

    // The default tool config has no Discord webhook.
    let dir = setup(&netbird.uri());
    let (_, _, code) = run(&["apply", "--json"], dir.path());
    assert_eq!(code, 0);
}
