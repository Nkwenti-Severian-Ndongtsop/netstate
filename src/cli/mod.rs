pub mod args;

use std::path::{Path, PathBuf};

use crate::api::client::NetBirdClient;
use crate::banner;
use crate::config;
use crate::engine;
use crate::engine::diff::GroupStatus;
use crate::engine::state::{Decision, Ledger, StateStore};
use crate::errors::NetstateError;
use args::{Cli, Command};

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

    tracing::info!(groups = server_config.groups.len(), "config loaded");

    // Validate each group.
    let mut errors = Vec::new();
    for group in &server_config.groups {
        if let Err(e) = group.validate() {
            tracing::error!(group = %group.name, "{e}");
            errors.push(e);
        } else {
            tracing::debug!(group = %group.name, "group validated OK");
        }
    }

    // Check for duplicate group names.
    let mut seen = std::collections::HashSet::new();
    for group in &server_config.groups {
        if !seen.insert(&group.name) {
            let e = crate::resources::errors::ResourceError::DuplicateName {
                resource: "group".to_string(),
                name: group.name.clone(),
            };
            tracing::error!("{e}");
            errors.push(e);
        }
    }

    if errors.is_empty() {
        tracing::info!(
            "validation passed: {} groups, 0 errors",
            server_config.groups.len()
        );
        println!("Validation passed.");
        Ok(())
    } else {
        let count = errors.len();
        Err(NetstateError::ValidationFailed { count })
    }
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
        println!("no group resources in scope for this config");
        return;
    }

    println!("plan:");
    for status in &scan.statuses {
        let key = Ledger::key("group", status.name());
        let decision = ledger
            .entry(&key)
            .map(|e| e.decision)
            .unwrap_or(Decision::Pending);

        match status {
            GroupStatus::InSync { name } => {
                println!("  = {name:<24} in sync");
            }
            GroupStatus::DeclaredNew { name } => {
                println!("  + {name:<24} will be created");
            }
            GroupStatus::ManualNew { name } => match decision {
                Decision::Keep => println!("  ^ {name:<24} keep — group adopted"),
                Decision::Discard => println!("  - {name:<24} discard — will be deleted on apply"),
                _ => println!("  ! {name:<24} PENDING — created outside git"),
            },
            GroupStatus::ManualModified { name } => match decision {
                Decision::Keep => println!("  ^ {name:<24} keep — manual changes adopted"),
                Decision::Discard => println!("  ~ {name:<24} discard — will be restored on apply"),
                _ => println!("  ! {name:<24} PENDING — modified outside git"),
            },
            GroupStatus::ManualDeleted { name } => match decision {
                Decision::Keep => println!("  ^ {name:<24} keep — deletion accepted"),
                Decision::Discard => {
                    println!("  + {name:<24} discard — will be restored on apply")
                }
                _ => println!("  ! {name:<24} PENDING — deleted outside git"),
            },
        }
    }

    println!("{} resource(s) analyzed", scan.statuses.len());
}

fn print_report(report: &engine::ApplyReport) {
    for change in report.changes() {
        match change {
            engine::Change::Created { name } => println!("+ created group \"{name}\""),
            engine::Change::Unchanged { name } => println!("= group \"{name}\" already in sync"),
            engine::Change::Deleted { name } => {
                println!("- deleted group \"{name}\" (rejected manual group)")
            }
            engine::Change::Restored { name } => {
                println!("+ restored group \"{name}\" (discarded manual change)")
            }
            engine::Change::KeptManual { name } => {
                println!("^ kept manual group \"{name}\"")
            }
            engine::Change::SkippedPending { name } => {
                println!("! group \"{name}\" skipped — pending review")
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
