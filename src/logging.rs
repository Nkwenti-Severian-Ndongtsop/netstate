use tracing_subscriber::{fmt, EnvFilter};

/// Initialize the tracing subscriber for structured logging.
///
/// Log level is controlled by the `RUST_LOG` environment variable:
///
///   - `error`  — only errors (quietest)
///   - `warn`   — warnings and errors (default)
///   - `info`   — what the tool is doing (recommended for CI)
///   - `debug`  — detailed state, API calls, config parsing
///   - `trace`  — full diffs, raw API responses (noisiest)
///
/// If `RUST_LOG` is not set, defaults to `warn`.
pub fn init() {
    fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("warn")),
        )
        .with_target(false)
        .with_thread_ids(false)
        .init();
}
