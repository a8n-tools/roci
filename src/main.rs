use clap::Parser;
use tracing::{error, info};
use tracing_subscriber::EnvFilter;

use roci::{bootstrap, server, Agent, AgentConfig, BootstrapConfig, Cli, Command, ServerConfig};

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
        Command::Server {
            port,
            database_url,
            embedded_agent,
            volume_base,
        } => {
            let mut config = ServerConfig::new(port, database_url);
            if embedded_agent {
                info!("Embedded agent enabled with volume base {:?}", volume_base);
                config = config.with_embedded_agent(volume_base);
            }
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

            let config = AgentConfig {
                server_url: server,
                volume_base,
                totp,
            };

            let agent = Agent::new(config).await?;

            // Run the agent
            if let Err(e) = agent.run().await {
                error!("Agent error: {}", e);
                agent.shutdown().await;
                return Err(e.into());
            }
        }
    }

    Ok(())
}
