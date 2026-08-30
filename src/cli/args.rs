use clap::{Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    name = "netstate",
    version,
    about = "Declarative state reconciliation for NetBird",
    long_about = "netstate keeps your NetBird organization in sync with declarative YAML configuration.\n\n\
                  It detects manual changes made through the dashboard, records them in a state ledger,\n\
                  and surfaces them for explicit human review — keep or discard — before acting on them."
)]
pub struct Cli {
    /// Path to config directory or file.
    ///
    /// Defaults to the current directory. Can point to a single YAML file
    /// or a directory containing multiple YAML files that will be merged.
    #[arg(global = true, default_value = ".", value_name = "PATH")]
    pub path: PathBuf,

    /// Path to tool config file (JSON).
    ///
    /// Defaults to `netstate.config.json` in the current directory.
    #[arg(
        global = true,
        long = "config",
        default_value = "netstate.config.json",
        value_name = "FILE"
    )]
    pub config: PathBuf,

    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Validate config files and dependency graph.
    ///
    /// Parses all YAML/JSON config, resolves cross-references between
    /// resources (e.g. Peer → Group), and reports any errors. Makes
    /// no API calls and modifies nothing.
    Validate,

    /// Fetch live state and show what would change.
    ///
    /// Compares declared config against the live NetBird organization
    /// and prints a diff report. Includes any newly-detected manual
    /// changes. Nothing is applied.
    Plan,

    /// Apply declared state to NetBird.
    ///
    /// Runs the plan, then applies in-sync and declared changes in
    /// dependency order (Group → Peer → Policy). Resources with
    /// `decision: pending` are skipped in `review` mode or reverted
    /// in `reject` mode.
    Apply,
}
