use std::path::{Path, PathBuf};

use crate::api::client::NetBirdClient;
use crate::banner;
use crate::cli::args::{Cli, Command};
use crate::config;
use crate::engine;
use crate::engine::state::{Decision, Entry, Ledger, StateStore};
use crate::engine::{ApplyReport, ResourceStatus, Scan};
use crate::errors::NetstateError;

use clap::Parser;

/// Run the CLI. Called from `main()`.
pub async fn run() -> Result<(), NetstateError> {
    let cli = Cli::parse();

    // Load tool config for banner display and command execution.
    let tool_config = config::tool::load(&cli.config)?;

    // Display the banner for interactive use. In machine-readable mode
    // (`--json`, e.g. the ArgoCD reconcile Job) it is skipped entirely so
    // logs stay clean and stdout carries only the JSON document.
    if !cli.json {
        banner::print(&tool_config, false);
    }

    let state_path = cli
        .state_file
        .clone()
        .unwrap_or_else(|| PathBuf::from(tool_config.state_file_path()));

    match cli.command {
        Command::Validate => cmd_validate(&cli.path),
        Command::Plan => cmd_plan(&cli.path, &tool_config, &state_path, cli.json).await,
        Command::Apply => {
            cmd_apply(
                &cli.path,
                &tool_config,
                &state_path,
                cli.json,
                cli.fail_on_pending,
            )
            .await
        }
        Command::Review {
            keep,
            discard,
            keep_all,
            discard_all,
        } => cmd_review(&state_path, &keep, &discard, keep_all, discard_all),
        Command::History { manual_kept } => cmd_history(&state_path, manual_kept),
        Command::Ping => cmd_ping(&tool_config).await,
    }
}

/// Verify connectivity and credentials against the NetBird API.
async fn cmd_ping(tool_config: &config::tool::ToolConfig) -> Result<(), NetstateError> {
    let client = NetBirdClient::new(&tool_config.netbird)?;
    client.ping().await?;
    println!(
        "connected to NetBird API at {}",
        tool_config.netbird.base_url()
    );
    Ok(())
}

fn cmd_validate(path: &Path) -> Result<(), NetstateError> {
    tracing::info!(path = %path.display(), "loading server config");

    let server_config = config::server::load(path)?;

    tracing::info!(
        groups = server_config.groups.len(),
        peers = server_config.peers.len(),
        policies = server_config.policies.len(),
        posture_checks = server_config.posture_checks.len(),
        networks = server_config.networks.len(),
        nameserver_groups = server_config.nameserver_groups.len(),
        dns_settings = server_config.dns_settings.is_some(),
        setup_keys = server_config.setup_keys.len(),
        "config loaded"
    );

    // Validate field-level rules, duplicates, and the dependency graph
    // (groups→peers, policies→groups) — all before any network call.
    engine::dependency::validate_declarations(&server_config)?;

    println!(
        "Validation passed: {} groups, {} peers, {} policies, {} posture checks, {} networks, {} nameserver groups, {} dns settings, {} setup keys.",
        server_config.groups.len(),
        server_config.peers.len(),
        server_config.policies.len(),
        server_config.posture_checks.len(),
        server_config.networks.len(),
        server_config.nameserver_groups.len(),
        usize::from(server_config.dns_settings.is_some()),
        server_config.setup_keys.len()
    );
    Ok(())
}

/// Analyze the live org and stage new pending manual changes, then print what
/// apply would do — without touching NetBird.
async fn cmd_plan(
    path: &Path,
    tool_config: &config::tool::ToolConfig,
    state_path: &Path,
    json: bool,
) -> Result<(), NetstateError> {
    tracing::info!(path = %path.display(), "loading server config for plan");

    let server_config = config::server::load(path)?;
    let client = NetBirdClient::new(&tool_config.netbird)?;
    let store = StateStore::new(state_path.to_path_buf());
    tracing::debug!(state_file = %store.path().display(), "using state ledger");

    let mut ledger = store.load()?;
    let before = ledger.clone();
    let scan = engine::scan(&client, &server_config, tool_config, &mut ledger).await?;
    if ledger != before {
        store.save(&ledger)?;
    }
    notify_pending(tool_config, &scan.new_pending).await;

    if json {
        println!("{}", plan_json(&scan, &ledger));
    } else {
        render_plan(&scan, &ledger);
    }
    Ok(())
}

/// Apply declared state, honoring manual-change decisions in the ledger.
async fn cmd_apply(
    path: &Path,
    tool_config: &config::tool::ToolConfig,
    state_path: &Path,
    json: bool,
    fail_on_pending: bool,
) -> Result<(), NetstateError> {
    tracing::info!(path = %path.display(), "loading server config for apply");

    let server_config = config::server::load(path)?;
    let client = NetBirdClient::new(&tool_config.netbird)?;
    let store = StateStore::new(state_path.to_path_buf());
    tracing::debug!(state_file = %store.path().display(), "using state ledger");

    let mut ledger = store.load()?;
    let before = ledger.clone();
    let report = engine::apply(&client, &server_config, tool_config, &mut ledger).await?;
    if ledger != before {
        store.save(&ledger)?;
    }
    notify_pending(tool_config, report.new_pending()).await;

    if json {
        println!("{}", report_json(&report));
    } else {
        print_report(&report);
    }

    if fail_on_pending && report.pending() > 0 {
        eprintln!(
            "error: {} manual change(s) still pending review",
            report.pending()
        );
        std::process::exit(2);
    }
    Ok(())
}

/// Best-effort chat notification (Discord now, Slack later) for newly-staged
/// pending manual changes.
///
/// Notifications are advisory: a delivery failure is logged (never fatal) and
/// nothing is sent when no channel is configured or no change is fresh, so a
/// given manual change alerts exactly once. Whether a channel is enabled and
/// configured is logged every run so it is always visible in the logs.
async fn notify_pending(tool_config: &config::tool::ToolConfig, pending: &[engine::NewPending]) {
    let Some(webhook_url) = tool_config.discord_webhook_url() else {
        tracing::info!(
            "notifications not configured (no Discord webhook) - new pending \
             changes will not be posted to Discord/Slack"
        );
        return;
    };
    if pending.is_empty() {
        tracing::info!("notifications enabled via Discord; no new pending changes to report");
        return;
    }

    tracing::info!(
        count = pending.len(),
        "notifications enabled via Discord; posting new pending manual changes"
    );
    let content = crate::notify::build_pending_message(pending);
    match crate::notify::discord(&webhook_url, &content).await {
        Ok(()) => tracing::info!(
            count = pending.len(),
            "notification sent on Discord for new pending manual changes"
        ),
        Err(e) => tracing::warn!(
            error = %e,
            "failed to send Discord notification (continuing without it)"
        ),
    }
}

/// List pending manual changes, or resolve them to keep/discard.
fn cmd_review(
    state_path: &Path,
    keep: &[String],
    discard: &[String],
    keep_all: bool,
    discard_all: bool,
) -> Result<(), NetstateError> {
    let store = StateStore::new(state_path.to_path_buf());

    // No resolution flags: just list what is waiting on a decision.
    if keep.is_empty() && discard.is_empty() && !keep_all && !discard_all {
        let pending = engine::list_pending(&store)?;
        if pending.is_empty() {
            println!("no pending manual changes");
        } else {
            println!("pending manual changes:");
            for key in pending {
                println!("  - {key}");
            }
        }
        return Ok(());
    }

    let report = engine::review(&store, keep, discard, keep_all, discard_all)?;
    println!(
        "{} resolved, {} still pending",
        report.resolved, report.remaining
    );
    Ok(())
}

/// Present the analysis from a `plan` / analysis pass as human-readable lines.
fn render_plan(scan: &engine::Scan, ledger: &Ledger) {
    if scan.statuses.is_empty() {
        println!("no resources in scope for this config");
        return;
    }

    println!("plan:");
    for status in &scan.statuses {
        let key = Ledger::key(status.kind(), status.name());
        let decision = ledger
            .entry(&key)
            .map(|e| e.decision)
            .unwrap_or(Decision::Pending);

        let label = format!("{} {}", status.kind(), status.name());
        match status {
            ResourceStatus::InSync { .. } => {
                println!("  = {label:<32} in sync");
            }
            ResourceStatus::DeclaredNew { .. } => {
                println!("  + {label:<32} will be created");
            }
            ResourceStatus::ManualNew { .. } => match decision {
                Decision::Keep => println!("  ^ {label:<32} keep — resource adopted"),
                Decision::Discard => println!("  - {label:<32} discard — will be deleted on apply"),
                _ => println!("  ! {label:<32} PENDING — created outside the config file"),
            },
            ResourceStatus::ManualModified { declared, live, .. } => match decision {
                Decision::Keep => println!("  ^ {label:<32} keep — manual change adopted"),
                Decision::Discard => println!(
                    "  ~ {label:<32} discard — restored on apply ({} → {})",
                    engine::display_members(live),
                    engine::display_members(declared)
                ),
                _ => println!(
                    "  ! {label:<32} PENDING — modified outside the config file ({} → {})",
                    engine::display_members(live),
                    engine::display_members(declared)
                ),
            },
            ResourceStatus::ManualDeleted { .. } => match decision {
                Decision::Keep => println!("  ^ {label:<32} keep — deletion accepted"),
                Decision::Discard => {
                    println!("  + {label:<32} discard — will be restored on apply")
                }
                _ => println!("  ! {label:<32} PENDING — deleted outside the config file"),
            },
        }
    }

    println!("{} resource(s) analyzed", scan.statuses.len());
}

fn print_report(report: &engine::ApplyReport) {
    for change in report.changes() {
        let (kind, name) = match change {
            engine::Change::Created { kind, name }
            | engine::Change::Unchanged { kind, name }
            | engine::Change::Deleted { kind, name }
            | engine::Change::Restored { kind, name }
            | engine::Change::KeptManual { kind, name }
            | engine::Change::SkippedPending { kind, name } => (*kind, name.as_str()),
        };
        match change {
            engine::Change::Created { .. } => println!("+ created {kind} \"{name}\""),
            engine::Change::Unchanged { .. } => println!("= {kind} \"{name}\" already in sync"),
            engine::Change::Deleted { .. } => {
                println!("- deleted {kind} \"{name}\" (rejected manual resource)")
            }
            engine::Change::Restored { .. } => {
                println!("+ restored {kind} \"{name}\" (discarded manual change)")
            }
            engine::Change::KeptManual { .. } => {
                println!("^ kept manual {kind} \"{name}\"")
            }
            engine::Change::SkippedPending { .. } => {
                println!("! {kind} \"{name}\" skipped — pending review")
            }
        }
    }

    if report.changes().is_empty() {
        println!("nothing to do");
    } else {
        println!(
            "apply summary: {} added, {} in sync, {} deleted, {} kept, {} pending review",
            report.added(),
            report.nochange(),
            report.deleted(),
            report.kept(),
            report.pending()
        );
    }
}

/// Print the ledger's per-resource history, optionally restricted to manual
/// resources adopted with a `keep` decision.
fn cmd_history(state_path: &Path, manual_kept: bool) -> Result<(), NetstateError> {
    let store = StateStore::new(state_path.to_path_buf());
    let ledger = store.load()?;

    let mut shown = 0;
    for (key, entry) in &ledger.resources {
        let keep_resolved = entry.origin == crate::engine::state::Origin::Manual
            && entry.decision == Decision::Keep;
        if manual_kept && !keep_resolved {
            continue;
        }
        if shown > 0 {
            println!();
        }
        print!("{}", format_entry(key, entry));
        shown += 1;
    }

    if shown == 0 {
        let suffix = if manual_kept {
            " (no manual resources keep-resolved)"
        } else {
            ""
        };
        println!("no ledger entries{suffix}");
    }
    Ok(())
}

pub fn format_entry(key: &str, entry: &Entry) -> String {
    let mut out = String::new();
    out.push_str(key);
    out.push('\n');
    out.push_str(&format!("  decision: {}\n", decision_str(entry.decision)));
    out.push_str(&format!("  origin:   {}\n", origin_str(entry.origin)));
    match &entry.declared_hash {
        Some(h) => out.push_str(&format!("  declared: {}\n", short_hash(h))),
        None => out.push_str("  declared: -\n"),
    }
    for event in &entry.history {
        out.push_str(&format!(
            "  {} {} {}\n",
            format_epoch(epoch_from(&event.at)),
            event.event,
            event.detail
        ));
    }
    out
}

fn origin_str(origin: crate::engine::state::Origin) -> &'static str {
    match origin {
        crate::engine::state::Origin::Declared => "declared",
        crate::engine::state::Origin::Manual => "manual",
    }
}

fn decision_str(decision: Decision) -> &'static str {
    match decision {
        Decision::Applied => "applied",
        Decision::Pending => "pending",
        Decision::Keep => "keep",
        Decision::Discard => "discard",
    }
}

fn short_hash(hash: &str) -> String {
    hash.chars().take(12).collect()
}

fn epoch_from(at: &str) -> i64 {
    at.parse().unwrap_or(0)
}

/// Format an epoch-seconds string as RFC 3339 UTC (`YYYY-MM-DDTHH:MM:SSZ`).
/// Values too far outside the representable range fall back to the raw input.
pub fn format_epoch(secs: i64) -> String {
    match chrono::DateTime::from_timestamp(secs, 0) {
        Some(dt) => dt.to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        None => secs.to_string(),
    }
}

/// Machine-readable view of a plan: every analyzed resource with its status
/// and the recorded decision, suitable for CI assertions and PR annotations.
fn plan_json(scan: &Scan, ledger: &Ledger) -> String {
    let resources: Vec<serde_json::Value> = scan
        .statuses
        .iter()
        .map(|status| {
            let key = Ledger::key(status.kind(), status.name());
            let decision = ledger
                .entry(&key)
                .map(|e| e.decision)
                .unwrap_or(Decision::Pending);
            let mut resource = serde_json::json!({
                "kind": status.kind(),
                "name": status.name(),
                "status": status_str(status),
                "decision": decision_str(decision),
            });
            if let ResourceStatus::ManualModified { declared, live, .. } = status {
                resource["declared"] = serde_json::to_value(declared).unwrap_or_default();
                resource["live"] = serde_json::to_value(live).unwrap_or_default();
            }
            resource
        })
        .collect();

    serde_json::to_string_pretty(&serde_json::json!({
        "analyzed": scan.statuses.len(),
        "pending": scan
            .statuses
            .iter()
            .filter(|s| {
                !matches!(s, ResourceStatus::InSync { .. })
                    && matches!(
                        ledger
                            .entry(&Ledger::key(s.kind(), s.name()))
                            .map(|e| e.decision)
                            .unwrap_or(Decision::Pending),
                        Decision::Pending
                    )
            })
            .count(),
        "resources": resources,
    }))
    .expect("plan JSON serialization cannot fail")
}

fn status_str(status: &ResourceStatus) -> &'static str {
    match status {
        ResourceStatus::InSync { .. } => "in_sync",
        ResourceStatus::DeclaredNew { .. } => "declared_new",
        ResourceStatus::ManualNew { .. } => "manual_new",
        ResourceStatus::ManualModified { .. } => "manual_modified",
        ResourceStatus::ManualDeleted { .. } => "manual_deleted",
    }
}

/// Machine-readable view of an apply run: each change plus the summary.
fn report_json(report: &ApplyReport) -> String {
    let changes: Vec<serde_json::Value> = report
        .changes()
        .iter()
        .map(|change| {
            let (action, kind, name) = match change {
                engine::Change::Created { kind, name } => ("created", *kind, name),
                engine::Change::Unchanged { kind, name } => ("unchanged", *kind, name),
                engine::Change::Deleted { kind, name } => ("deleted", *kind, name),
                engine::Change::Restored { kind, name } => ("restored", *kind, name),
                engine::Change::KeptManual { kind, name } => ("kept_manual", *kind, name),
                engine::Change::SkippedPending { kind, name } => ("skipped_pending", *kind, name),
            };
            serde_json::json!({ "action": action, "kind": kind, "name": name })
        })
        .collect();

    serde_json::to_string_pretty(&serde_json::json!({
        "changes": changes,
        "summary": {
            "added": report.added(),
            "in_sync": report.nochange(),
            "deleted": report.deleted(),
            "kept": report.kept(),
            "pending": report.pending(),
        }
    }))
    .expect("report JSON serialization cannot fail")
}
