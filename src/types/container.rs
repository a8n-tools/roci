//! Container-related types for ROCI.
//!
//! Containers are the individual OCI containers running on agent hosts.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// Unique identifier for a container (Docker container ID)
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ContainerId(pub String);

impl std::fmt::Display for ContainerId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// State of a container
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase", tag = "status")]
pub enum ContainerState {
    /// Container is running
    Running,
    /// Container is stopped
    Stopped,
    /// Container is in a restart loop
    Restarting,
    /// Container has exited with a code
    Exited {
        /// Exit code from the container
        code: i32,
    },
    /// Container is paused
    Paused,
    /// Container is dead (unrecoverable)
    Dead,
}

/// A container running on an agent
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Container {
    /// Docker container ID
    pub id: ContainerId,
    /// Container name
    pub name: String,
    /// Image the container is running
    pub image: String,
    /// Current state of the container
    pub state: ContainerState,
    /// Docker Compose project name (if part of a compose stack)
    pub compose_project: Option<String>,
    /// Container labels
    pub labels: HashMap<String, String>,
}
