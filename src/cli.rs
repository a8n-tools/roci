use std::path::PathBuf;

use clap::{Parser, Subcommand};

use crate::config::{AgentConfig, BootstrapConfig, ServerConfig};

/// ROCI - Rust OCI Container Management
///
/// A container management system for OCI-compliant containers (Docker).
/// Provides a unified interface for deploying, managing, and monitoring
/// containerized applications across one or more hosts.
#[derive(Parser, Debug)]
#[command(name = "roci")]
#[command(author, version, about, long_about = None)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand, Debug)]
pub enum Command {
    /// Run the bootstrap wizard to deploy the ROCI stack
    ///
    /// The bootstrap wizard helps you set up PostgreSQL, Infisical,
    /// and the ROCI server on your Docker host.
    Bootstrap {
        /// Port to run the bootstrap web wizard on
        #[arg(short, long, default_value = "8888")]
        port: u16,
    },

    /// Run the ROCI server
    ///
    /// The server provides the web UI, API, and coordinates agents.
    Server {
        /// Port to run the server on
        #[arg(short, long, default_value = "8080")]
        port: u16,

        /// PostgreSQL database URL
        #[arg(
            long,
            env = "DATABASE_URL",
            default_value = "postgres://roci:roci@localhost:5432/roci"
        )]
        database_url: String,

        /// Enable embedded agent for managing containers on localhost.
        /// This eliminates the need for a separate agent installation when
        /// the server should manage containers on the same host.
        #[arg(long, default_value = "false")]
        embedded_agent: bool,

        /// Base path for volume mounts when using embedded agent.
        /// Only used when --embedded-agent is enabled.
        #[arg(long, default_value = "/opt/roci/data")]
        volume_base: PathBuf,
    },

    /// Run the ROCI agent on a Docker host
    ///
    /// The agent connects to a ROCI server, receives commands,
    /// and manages containers on this host.
    Agent {
        /// URL of the ROCI server to connect to
        #[arg(short, long)]
        server: String,

        /// Base path for volume mounts on this agent
        #[arg(short, long)]
        volume_base: PathBuf,

        /// TOTP code for registration (if required by server policy)
        #[arg(short, long)]
        totp: Option<String>,
    },
}

impl Command {
    /// Convert the bootstrap command to a BootstrapConfig
    pub fn into_bootstrap_config(self) -> Option<BootstrapConfig> {
        match self {
            Command::Bootstrap { port } => Some(BootstrapConfig { port }),
            _ => None,
        }
    }

    /// Convert the server command to a ServerConfig
    pub fn into_server_config(self) -> Option<ServerConfig> {
        match self {
            Command::Server {
                port,
                database_url,
                embedded_agent,
                volume_base,
            } => {
                let mut config = ServerConfig::new(port, database_url);
                if embedded_agent {
                    config = config.with_embedded_agent(volume_base);
                }
                Some(config)
            }
            _ => None,
        }
    }

    /// Convert the agent command to an AgentConfig
    pub fn into_agent_config(self) -> Option<AgentConfig> {
        match self {
            Command::Agent {
                server,
                volume_base,
                totp,
            } => Some(AgentConfig {
                server_url: server,
                volume_base,
                totp,
            }),
            _ => None,
        }
    }
}
