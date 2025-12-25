//! Bootstrap mode for ROCI.
//!
//! The bootstrap module provides a web-based setup wizard that helps users
//! deploy the complete ROCI stack (PostgreSQL, Infisical, and ROCI server).

mod deploy;
mod handlers;
mod server;
mod stack;
mod state;

pub use deploy::{deploy_stack, DeployConfig, DeployResult, DeployStatus, StackDeployer};
pub use server::run_bootstrap;
pub use stack::{generate_compose_yml, StackConfig, COMPOSE_PROJECT_NAME};
pub use state::WizardState;
