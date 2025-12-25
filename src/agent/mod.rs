//! Agent mode for running on Docker hosts.
//!
//! The agent connects to a ROCI server and manages local containers.

pub mod agent;
pub mod connection;
pub mod discovery;
pub mod executor;

pub use agent::Agent;
pub use connection::ServerConnection;
pub use discovery::{ContainerDiscovery, DiscoveryResult};
pub use executor::CommandExecutor;
