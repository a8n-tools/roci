//! Bootstrap mode for ROCI.
//!
//! The bootstrap module provides a web-based setup wizard that helps users
//! deploy the complete ROCI stack (PostgreSQL, Infisical, and ROCI server).

mod handlers;
mod server;
mod state;

pub use server::run_bootstrap;
pub use state::WizardState;
