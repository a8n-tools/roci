//! WebSocket support for agent connections.
//!
//! This module handles WebSocket connections from agents, including:
//! - Connection upgrades at `/ws/agent`
//! - Session management for connected agents
//! - Message routing between agents and the server

pub mod handler;
pub mod session;

pub use handler::agent_ws;
pub use session::AgentSession;
