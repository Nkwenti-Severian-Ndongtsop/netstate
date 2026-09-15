use std::path::{Path, PathBuf};

use crate::api::client::NetBirdClient;
use crate::banner;
use crate::cli::args::{Cli, Command};
use crate::config;
use crate::engine;
use crate::engine::state::{Decision, Ledger, StateStore};
use crate::engine::ResourceStatus;
use crate::errors::NetstateError;

use clap::Parser;

/// Run the CLI. Called from `main()`.
pub async fn run() -> Result<(), NetstateError> {
    let cli = Cli::parse();

    // Load tool config for banner display and command execution.
    let tool_config = config::tool::load(&cli.config)?;

    // Display the banner before any command output.
    banner::print(&tool_config);

    let state_path = cli
        .state_file
        .clone()
        .unwrap_or_else(|| PathBuf::from(tool_config.state_file_path()));

    match cli.command {
        Command::Validate => cmd_validate(&cli.path),
        Command::Plan => cmd_plan(&cli.path, &tool_config, &state_path).await,
        Command::Apply => cmd_apply(&cli.path, &tool_config, &state_path).await,
        Command::Review {
            keep,
            discard,
            keep_all,
            discard_all,
        } => cmd_review(&state_path, &keep, &discard, keep_all, discard_all),
    }
}

fn cmd_validate(path: &Path) -> Result<(), NetstateError> {
    tracing::info!(path = %path.display(), "loading server config");

    let server_config = config::server::load(path)?;

    tracing::info!(
        groups = server_config.groups.len(),
        peers = server_config.peers.len(),
        policies = server_config.policies.len(),
        "config loaded"
    );

    // Validate field-level rules, duplicates, and the dependency graph
    // (groups→peers, policies→groups) — all before any network call.
    engine::dependency::validate_declarations(&server_config)?;

    println!(
        "Validation passed: {} groups, {} peers, {} policies.",
        server_config.groups.len(),
        server_config.peers.len(),
        server_config.policies.len()
    );
    Ok(())
}

/// Analyze the live org and stage new pending manual changes, then print what
/// apply would do — without touching NetBird.
async fn cmd_plan(
    path: &Path,
    tool_config: &config::tool::ToolConfig,
    state_path: &Path,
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

    render_plan(&scan, &ledger);
    Ok(())
}

/// Apply declared state, honoring manual-change decisions in the ledger.
async fn cmd_apply(
    path: &Path,
    tool_config: &config::tool::ToolConfig,
    state_path: &Path,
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

    print_report(&report);
    Ok(())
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
                _ => println!("  ! {label:<32} PENDING — created outside git"),
            },
            ResourceStatus::ManualModified { declared, live, .. } => match decision {
                Decision::Keep => println!("  ^ {label:<32} keep — manual change adopted"),
                Decision::Discard => println!(
                    "  ~ {label:<32} discard — restored on apply ({} → {})",
                    engine::display_members(live),
                    engine::display_members(declared)
                ),
                _ => println!(
                    "  ! {label:<32} PENDING — modified outside git ({} → {})",
                    engine::display_members(live),
                    engine::display_members(declared)
                ),
            },
            ResourceStatus::ManualDeleted { .. } => match decision {
                Decision::Keep => println!("  ^ {label:<32} keep — deletion accepted"),
                Decision::Discard => {
                    println!("  + {label:<32} discard — will be restored on apply")
                }
                _ => println!("  ! {label:<32} PENDING — deleted outside git"),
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
