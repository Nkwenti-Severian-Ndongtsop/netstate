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

    /// Path to the state ledger file.
    ///
    /// Overrides the `stateFile` tool-config setting. Defaults to
    /// `state.json` in the current directory.
    #[arg(global = true, long = "state-file", value_name = "FILE")]
    pub state_file: Option<PathBuf>,

    /// Emit machine-readable JSON instead of the human-readable report.
    ///
    /// Applies to `plan` and `apply`; combined with `--fail-on-pending` this
    /// is the CI-safe way to gate merges on a clean ledger.
    #[arg(global = true, long)]
    pub json: bool,

    /// Exit with status 2 when any manual change is still awaiting review.
    ///
    /// Useful in CI to fail a pipeline while the change remains pending.
    #[arg(global = true, long)]
    pub fail_on_pending: bool,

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
    /// Compares declared config against the live NetBird organization,
    /// stages any newly-detected manual changes as `pending` in the state
    /// ledger, and prints a diff report. Nothing is applied to NetBird.
    Plan,

    /// Apply declared state to NetBird.
    ///
    /// Runs the analysis, then applies declared changes in scope. Manual
    /// changes are honored according to `manualChanges.mode` and the
    /// recorded `keep`/`discard` decisions in the ledger.
    Apply,

    /// Review pending manual changes in the state ledger.
    ///
    /// With no options, lists every resource awaiting a decision. Use
    /// `--keep`/`--discard` (or `--keep-all`/`--discard-all`) to resolve
    /// them; the decision is recorded in the ledger for future `apply` runs.
    Review {
        /// Keep these pending manual changes (adopt them).
        #[arg(long, value_name = "NAME")]
        keep: Vec<String>,

        /// Discard these pending manual changes (revert to declared state).
        #[arg(long, value_name = "NAME")]
        discard: Vec<String>,

        /// Keep every pending manual change.
        #[arg(long)]
        keep_all: bool,

        /// Discard every pending manual change.
        #[arg(long)]
        discard_all: bool,
    },

    /// Inspect the state ledger's per-resource history.
    ///
    /// Lists every ledger entry with its recorded events. Use
    /// `--manual-kept` to bulk-list only resources that were created outside
    /// the config file and have been adopted with a `keep` decision.
    History {
        /// Only list resources with `origin: manual` that are `keep`-resolved.
        #[arg(long)]
        manual_kept: bool,
    },

    /// Verify connectivity and credentials against the NetBird API.
    ///
    /// Sends a lightweight authenticated request and reports whether the
    /// configured endpoint is reachable and the token is accepted. Makes no
    /// changes to your organization.
    Ping,
}
