//! ROCI - Rust OCI Container Management
//!
//! A container management system for OCI-compliant containers (Docker).
//! Provides a unified interface for deploying, managing, and monitoring
//! containerized applications across one or more hosts.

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
pub use templates::{
    NickelRenderer, TemplateCache, TemplateConfig, TemplateInfo, TemplateParser, TemplateRepository,
};
pub use types::{
    Agent as AgentInfo, AgentId, AgentMessage, AgentStatus, Application, ApplicationUri, Container,
    ContainerId, ContainerState, ManagementState, SecretRef, ServerMessage,
};
