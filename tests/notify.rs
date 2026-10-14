//! Tests for out-of-band notifications (Discord webhooks).

use netstate::engine::kinds::KIND_GROUP;
use netstate::engine::scan::NewPending;
use netstate::notify::{build_pending_message, discord, NotifyError};
use serde_json::json;
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn pending(kind: &'static str, name: &str, detail: &str) -> NewPending {
    NewPending {
        kind,
        name: name.to_string(),
        detail: detail.to_string(),
    }
}

#[test]
fn pending_message_lists_changes_and_review_hint() {
    let msg = build_pending_message(&[
        pending(
            KIND_GROUP,
            "prod-servers",
            "group 'prod-servers' modified outside the config file (declared: a, live: a, b)",
        ),
        pending(
            KIND_GROUP,
            "rogue",
            "group 'rogue' created outside the config file",
        ),
    ]);

    assert!(msg.contains("2 new manual changes"), "msg: {msg}");
    assert!(
        msg.contains("group 'prod-servers' modified outside the config file"),
        "msg: {msg}"
    );
    assert!(
        msg.contains("group 'rogue' created outside the config file"),
        "msg: {msg}"
    );
    assert!(msg.contains("What changed:"), "msg: {msg}");
    assert!(msg.contains("netstate review --keep <name>"), "msg: {msg}");
    assert!(
        msg.contains("netstate review --discard <name>"),
        "msg: {msg}"
    );
    assert!(msg.contains("--keep-all"), "msg: {msg}");
    assert!(msg.contains("--discard-all"), "msg: {msg}");
}

#[test]
fn pending_message_singular() {
    let msg = build_pending_message(&[pending(
        KIND_GROUP,
        "rogue",
        "group 'rogue' created outside the config file",
    )]);
    assert!(
        msg.contains("spotted 1 new manual change in NetBird"),
        "msg: {msg}"
    );
}

#[tokio::test]
async fn discord_posts_message_and_accepts_204() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/webhooks/123/abc"))
        .respond_with(ResponseTemplate::new(204))
        .mount(&server)
        .await;

    let url = format!("{}/api/webhooks/123/abc", server.uri());
    discord(&url, "hello from netstate")
        .await
        .expect("delivery succeeds");

    let requests = server.received_requests().await.unwrap();
    assert_eq!(requests.len(), 1);
    let body: serde_json::Value = serde_json::from_slice(&requests[0].body).unwrap();
    assert_eq!(body["content"], "hello from netstate");
}

#[tokio::test]
async fn discord_returns_error_on_non_success_status() {
    let server = MockServer::start().await;
    Mock::given(method("POST"))
        .and(path("/api/webhooks/123/abc"))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({ "message": "bad request" })))
        .mount(&server)
        .await;

    let url = format!("{}/api/webhooks/123/abc", server.uri());
    let err = discord(&url, "boom").await.unwrap_err();
    match err {
        NotifyError::Rejected { status, .. } => assert_eq!(status, 400),
        other => panic!("expected Rejected, got {other:?}"),
    }
}

#[tokio::test]
async fn discord_fails_on_unreachable_webhook() {
    // Nothing listens on this port, so the request cannot complete.
    let url = "http://127.0.0.1:1/webhooks/definitely-not-listening";
    let err = discord(url, "ping").await.unwrap_err();
    assert!(
        matches!(err, NotifyError::RequestFailed { .. }),
        "got {err:?}"
    );
}
