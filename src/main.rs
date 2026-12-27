use std::path::PathBuf;
use std::process::ExitCode;

use clap::Parser;
use log::{error, info};
use shipposting::config::Config;

/// Shows nearby ships on an e-paper display using AIS.
#[derive(Parser)]
#[command(version)]
struct Args {
    /// Settings file
    #[arg(long, default_value = "config.toml")]
    config: PathBuf,
}

fn main() -> ExitCode {
    // Logs go to stderr. Set RUST_LOG=debug for more detail.
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("info")).init();

    let config = match Config::load(&Args::parse().config) {
        Ok(config) => config,
        Err(e) => {
            error!("{e}");
            return ExitCode::FAILURE;
        }
    };
    info!(
        "config loaded: {} geofence points, UDP input on {}",
        config.geofence.points.len(),
        config.udp_listen
    );
    ExitCode::SUCCESS
}
