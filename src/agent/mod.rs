//! Agent mode for running on Docker hosts.
//!
//! The agent connects to a ROCI server and manages local containers.

#[allow(clippy::module_inception)]
pub mod agent;
pub mod connection;
pub mod discovery;
pub mod executor;

pub use agent::{Agent, AgentState};
pub use connection::{
    AgentMessage, ConnectionState, ContainerInfo, RegistrationResponse, ServerConnection,
    ServerMessage,
};
pub use discovery::{ContainerDiscovery, DiscoveryResult};
pub use executor::{AgentCommand, CommandExecutor, CommandResult};
