//! Server mode for ROCI.
//!
//! The server module provides the main ROCI server functionality including:
//! - JSON API at `/api/v1/*` for programmatic access
//! - Web UI at `/*` for browser-based management
//! - WebSocket support for agent communication
//! - Authentication and session management
//! - Certificate Authority for agent mTLS
//! - Deployment orchestration for "Save and Deploy" flows
//! - Embedded agent for managing containers on localhost

pub mod api;
pub mod ca;
pub mod deploy;
pub mod embedded_agent;
pub mod middleware;
pub mod policies;
#[allow(clippy::module_inception)]
pub mod server;
pub mod state;
pub mod web;
pub mod ws;

pub use ca::{CertificateAuthority, SharedCa};
pub use deploy::{
    DeployRequest, DeployResult, DeploymentOrchestrator, DeploymentProgress, DeploymentStatus,
    ImageRef, OrchestratorConfig, ValidationOptions,
};
pub use embedded_agent::{EmbeddedAgent, EmbeddedAgentConfig};
pub use server::run_server;
pub use state::AppState;
