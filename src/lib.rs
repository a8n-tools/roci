//! ROCI - Rust OCI Container Management
//!
//! A container management system for OCI-compliant containers (Docker).
//! Provides a unified interface for deploying, managing, and monitoring
//! containerized applications across one or more hosts.

pub mod cli;
pub mod config;
pub mod error;

pub use cli::{Cli, Command};
pub use config::{AgentConfig, BootstrapConfig, ServerConfig};
pub use error::{Result, RociError};
