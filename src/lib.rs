//! ROCI - Rust OCI Container Management
//!
//! A container management system for OCI-compliant containers (Docker).
//! Provides a unified interface for deploying, managing, and monitoring
//! containerized applications across one or more hosts.
//!
//! ## Operational Modes
//!
//! ROCI operates in three distinct modes:
//!
//! - **Bootstrap**: Web-based setup wizard for deploying the complete stack
//! - **Server**: Central management component with Web UI, REST API, and WebSocket handler
//! - **Agent**: Runs on Docker hosts to execute commands from the server
//!
//! ## Quick Start
//!
//! ```rust,ignore
//! use roci::{Cli, Command, ServerConfig, server};
//! use clap::Parser;
//!
//! #[tokio::main]
//! async fn main() -> anyhow::Result<()> {
//!     let cli = Cli::parse();
//!
//!     match cli.command {
//!         Command::Server { port, database_url } => {
//!             let config = ServerConfig::new(port, database_url);
//!             server::run_server(config).await?;
//!         }
//!         _ => {}
//!     }
//!
//!     Ok(())
//! }
//! ```
//!
//! ## Modules
//!
//! - [`agent`] - Agent mode for running on Docker hosts
//! - [`bootstrap`] - Bootstrap wizard for initial setup
//! - [`db`] - Database operations and repositories
//! - [`docker`] - Docker API integration
//! - [`infisical`] - Secrets management integration
//! - [`security`] - Volume validation and TLS/mTLS
//! - [`server`] - Server mode with API and WebSocket
//! - [`templates`] - Template management and Nickel rendering
//! - [`types`] - Core domain types

pub mod agent;
pub mod bootstrap;
pub mod cli;
pub mod config;
pub mod db;
pub mod docker;
pub mod error;
pub mod infisical;
pub mod security;
pub mod server;
pub mod templates;
pub mod types;

pub use agent::Agent;
pub use cli::{Cli, Command};
pub use config::{AgentConfig, BootstrapConfig, ServerConfig};
pub use db::{AgentRepository, SessionRepository};
pub use docker::{ComposeManager, ComposeResult, DockerClient, DockerVersion};
pub use error::{Result, RociError};
pub use infisical::{ApplicationDefinition, InfisicalClient, Secret, UserInfo};
pub use security::VolumeValidator;
pub use server::{EmbeddedAgent, EmbeddedAgentConfig};
pub use templates::{
    NickelRenderer, TemplateCache, TemplateConfig, TemplateInfo, TemplateParser, TemplateRepository,
};
pub use types::{
    Agent as AgentInfo, AgentId, AgentMessage, AgentStatus, Application, ApplicationUri, Container,
    ContainerId, ContainerState, ManagementState, SecretRef, ServerMessage,
};
