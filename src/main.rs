mod api;
mod banner;
mod cli;
mod config;
mod engine;
mod errors;
mod logging;
mod resources;

#[tokio::main]
async fn main() {
    logging::init();

    if let Err(e) = cli::run().await {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
