mod render;

use owo_colors::OwoColorize;

use crate::config::tool::ToolConfig;
use render::render_logo;

/// Colors from the NetBird brand palette.
const ORANGE: (u8, u8, u8) = (249, 115, 22);
const GRAY: (u8, u8, u8) = (139, 148, 158);
const DIM: (u8, u8, u8) = (33, 38, 45);
const WHITE: (u8, u8, u8) = (230, 237, 243);
const GREEN: (u8, u8, u8) = (63, 185, 80);
const BADGE_BG: (u8, u8, u8) = (28, 35, 51);
const BADGE_FG: (u8, u8, u8) = (121, 192, 255);
const CYAN: (u8, u8, u8) = (34, 211, 238);

/// Build-time configurable version.
/// Set `NETSTATE_VERSION` env var at compile time to override the default.
fn build_version() -> &'static str {
    option_env!("NETSTATE_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"))
}

/// Build-time configurable creator name.
/// Set `NETSTATE_CREATOR` env var at compile time to override the default.
fn build_creator() -> &'static str {
    option_env!("NETSTATE_CREATOR").unwrap_or("Nkwenti Severian N.")
}

/// Display the startup banner with tool version, managed resources,
/// and current manual-changes mode.
///
/// When machine-readable output is requested (`--json`), the banner is
/// printed to stderr so stdout carries only the JSON document.
pub fn print(config: &ToolConfig, to_stderr: bool) {
    let version = build_version();
    let creator = build_creator();

    // Logo
    emit!(to_stderr, "{}", render_logo());

    // Tagline
    emit!(
        to_stderr,
        "        {}",
        "declarative state reconciliation for NetBird"
            .truecolor(CYAN.0, CYAN.1, CYAN.2)
            .bold()
    );

    // Separator
    emit!(to_stderr, "");
    emit!(
        to_stderr,
        "        {}",
        "─────────────────────────────────────────────".truecolor(DIM.0, DIM.1, DIM.2)
    );

    // Stats block
    stat_line(to_stderr, "version", version);

    if config.resources.is_empty() {
        stat_line(to_stderr, "resources", "none configured");
    } else {
        stat_line(
            to_stderr,
            "resources",
            &format!("{} tracked", config.resources.len()),
        );
        emit!(
            to_stderr,
            "        {}   {}",
            "│".truecolor(DIM.0, DIM.1, DIM.2),
            config
                .resources
                .join("  ·  ")
                .to_string()
                .truecolor(GREEN.0, GREEN.1, GREEN.2)
        );
    }

    // Mode with badge
    emit!(
        to_stderr,
        "        {} {:<10} {}",
        "◆".truecolor(ORANGE.0, ORANGE.1, ORANGE.2),
        "mode".truecolor(GRAY.0, GRAY.1, GRAY.2),
        format!(" {} ", config.manual_changes.mode)
            .truecolor(BADGE_FG.0, BADGE_FG.1, BADGE_FG.2)
            .on_truecolor(BADGE_BG.0, BADGE_BG.1, BADGE_BG.2)
            .bold()
    );

    // Separator
    emit!(
        to_stderr,
        "        {}",
        "─────────────────────────────────────────────".truecolor(DIM.0, DIM.1, DIM.2)
    );

    // Creator credit
    emit!(
        to_stderr,
        "        {} {} {}",
        "◆".truecolor(ORANGE.0, ORANGE.1, ORANGE.2),
        "created by".truecolor(GRAY.0, GRAY.1, GRAY.2),
        creator.truecolor(ORANGE.0, ORANGE.1, ORANGE.2).bold()
    );

    emit!(to_stderr, "");
}

fn stat_line(to_stderr: bool, label: &str, value: &str) {
    emit!(
        to_stderr,
        "        {} {:<10} {}",
        "◆".truecolor(ORANGE.0, ORANGE.1, ORANGE.2),
        label.truecolor(GRAY.0, GRAY.1, GRAY.2),
        value.truecolor(WHITE.0, WHITE.1, WHITE.2).bold()
    );
}

/// Print a banner line to stdout or stderr depending on the requested sink.
macro_rules! emit {
    ($to_stderr:expr, $($arg:tt)*) => {
        if $to_stderr {
            eprintln!($($arg)*);
        } else {
            println!($($arg)*);
        }
    };
}
use emit;
