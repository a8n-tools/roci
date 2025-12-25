use clap::Parser;
use tracing::info;
use tracing_subscriber::EnvFilter;

use roci::{bootstrap, server, BootstrapConfig, Cli, Command, ServerConfig};

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // Initialize tracing subscriber with RUST_LOG env filter
    // Default to "info" level if RUST_LOG is not set
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));

    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(true)
        .init();

    // Parse CLI arguments
    let cli = Cli::parse();

    // Match on the subcommand and run the appropriate mode
    match cli.command {
        Command::Bootstrap { port } => {
            let config = BootstrapConfig { port };
            bootstrap::run_bootstrap(config).await?;
        }
        Command::Server { port, database_url } => {
            let config = ServerConfig::new(port, database_url);
            server::run_server(config).await?;
        }
        Command::Agent {
            server,
            volume_base,
            totp,
        } => {
            info!(
                "Starting agent mode connecting to {} with volume base {:?}",
                server, volume_base
            );
            if totp.is_some() {
                info!("TOTP code provided for registration");
            }
            // TODO: Implement agent mode
        }
    }

    Ok(())
}
