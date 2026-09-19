use netstate::cli;
use netstate::logging;

#[tokio::main]
async fn main() {
    logging::init();

    if let Err(e) = cli::run().await {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
