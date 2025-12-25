//! Server mode for ROCI.
//!
//! The server module provides the main ROCI server functionality including:
//! - JSON API at `/api/v1/*` for programmatic access
//! - Web UI at `/*` for browser-based management
//! - WebSocket support for agent communication
//! - Authentication and session management

pub mod api;
pub mod middleware;
pub mod policies;
pub mod server;
pub mod state;
pub mod web;
pub mod ws;

pub use server::run_server;
pub use state::AppState;
