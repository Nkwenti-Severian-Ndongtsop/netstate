//! Best-effort out-of-band notifications.
//!
//! Currently only Discord webhooks are supported. Notifications are strictly
//! advisory: a delivery failure is surfaced as an error that the caller may
//! log and move on from — it must never fail the reconciliation itself.

use std::fmt;
use std::time::Duration;

use serde::Serialize;

use crate::engine::scan::NewPending;

/// Per-request timeout applied to every webhook POST.
const WEBHOOK_TIMEOUT_SECS: u64 = 10;

/// Errors sending an out-of-band notification.
#[derive(Debug)]
pub enum NotifyError {
    /// The webhook server rejected the request (non-2xx status).
    Rejected { status: u16, message: String },
    /// The request could not be completed (DNS, connect, timeout, TLS, ...).
    RequestFailed { source: reqwest::Error },
}

impl fmt::Display for NotifyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Rejected { status, message } => write!(
                f,
                "notification webhook rejected the request (HTTP {status}): {message}"
            ),
            Self::RequestFailed { source } => {
                write!(f, "notification webhook request failed: {source}")
            }
        }
    }
}

impl std::error::Error for NotifyError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Rejected { .. } => None,
            Self::RequestFailed { source } => Some(source),
        }
    }
}

/// The JSON payload Discord webhooks accept. Only `content` is used; the
/// message is deliberately plain text so it renders in every Discord client.
#[derive(Serialize)]
struct DiscordPayload<'a> {
    content: &'a str,
}

/// POST a plain-text message to a Discord webhook.
///
/// Discord responds `204 No Content` on success; any other status is surfaced
/// as a typed error. The webhook URL is a bearer secret and is never logged.
pub async fn discord(webhook_url: &str, content: &str) -> Result<(), NotifyError> {
    tracing::debug!("sending Discord webhook notification");

    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(WEBHOOK_TIMEOUT_SECS))
        .build()
        .map_err(|e| NotifyError::RequestFailed { source: e })?;

    let resp = client
        .post(webhook_url)
        .json(&DiscordPayload { content })
        .send()
        .await
        .map_err(|e| NotifyError::RequestFailed { source: e })?;

    let status = resp.status();
    if status.is_success() {
        tracing::info!("Discord webhook notification delivered");
        return Ok(());
    }

    let message = resp.text().await.unwrap_or_default();
    tracing::warn!(
        status = status.as_u16(),
        "Discord webhook rejected notification"
    );
    Err(NotifyError::Rejected {
        status: status.as_u16(),
        message: message.chars().take(300).collect(),
    })
}

/// Build the human-friendly chat message describing newly-staged pending
/// manual changes and how to review them. Written to be warm and actionable,
/// not a raw dump of the ledger.
pub fn build_pending_message(pending: &[NewPending]) -> String {
    let n = pending.len();
    let what = if n == 1 { "change" } else { "changes" };

    let mut out = format!(
        "Heads up! netstate spotted {n} new manual {what} in NetBird, made \
         outside the config repo (usually through the dashboard). \
         Nothing was overwritten - each one is staged as pending until a \
         human decides what to do."
    );

    out.push_str("\n\nWhat changed:");
    for change in pending {
        out.push_str("\n  - ");
        out.push_str(&change.detail);
    }

    out.push_str("\n\nHow to review:");
    out.push_str("\n  - Keep a change:       netstate review --keep <name>");
    out.push_str("\n  - Revert a change:     netstate review --discard <name>");
    out.push_str("\n  - Everything at once:  netstate review --keep-all / --discard-all");
    out.push_str("\n\nRun `netstate review` (no arguments) to see the full list.");
    out
}
