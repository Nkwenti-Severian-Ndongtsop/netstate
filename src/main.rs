mod api;
mod banner;
mod cli;
mod config;
mod errors;
mod logging;
mod resources;

fn main() {
    logging::init();

    if let Err(e) = cli::run() {
        tracing::error!("{e}");
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
