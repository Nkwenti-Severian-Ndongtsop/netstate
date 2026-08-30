pub mod args;

use crate::banner;
use crate::config;
use crate::errors::NetstateError;
use args::{Cli, Command};

use clap::Parser;

/// Run the CLI. Called from `main()`.
pub fn run() -> Result<(), NetstateError> {
    let cli = Cli::parse();

    // Load tool config for banner display.
    let tool_config = config::tool::load(&cli.config)?;

    // Display the banner before any command output.
    banner::print(&tool_config);

    match cli.command {
        Command::Validate => cmd_validate(&cli.path),
        Command::Plan => cmd_plan(&cli.path),
        Command::Apply => cmd_apply(&cli.path),
    }
}

fn cmd_validate(path: &std::path::Path) -> Result<(), NetstateError> {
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
        tracing::error!(count, "validation failed");
        Err(NetstateError::ValidationFailed { count })
    }
}

fn cmd_plan(_path: &std::path::Path) -> Result<(), NetstateError> {
    tracing::info!("plan command not yet implemented (v0.2)");
    Err(NetstateError::Internal(
        "plan command is not yet implemented. It will be available in v0.2.".to_string(),
    ))
}

fn cmd_apply(_path: &std::path::Path) -> Result<(), NetstateError> {
    tracing::info!("apply command not yet implemented (v0.1)");
    Err(NetstateError::Internal(
        "apply command is not yet implemented. It will be available in v0.1.".to_string(),
    ))
}
