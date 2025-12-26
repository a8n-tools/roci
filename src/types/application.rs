//! Application-related types for ROCI.
//!
//! Applications are collections of containers managed as a single unit,
//! typically defined by a docker-compose.yml file.

use serde::{Deserialize, Serialize};

use super::agent::AgentId;
use super::container::ContainerId;

/// URI identifying an application (e.g., `https://blog.example.com`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ApplicationUri(pub String);

impl std::fmt::Display for ApplicationUri {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Whether an application is managed by ROCI or discovered externally
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ManagementState {
    /// Discovered on agent boot, not deployed by ROCI.
    /// Read-only in UI. Can view, inspect, start, and stop.
    Unmanaged,
    /// Deployed by ROCI. Source of truth is in Infisical.
    /// Full lifecycle control.
    Managed,
}

/// An application in the ROCI system
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Application {
    /// URI identifying this application
    pub uri: ApplicationUri,
    /// Human-readable name
    pub name: String,
    /// Whether this application is managed by ROCI
    pub state: ManagementState,
    /// Agent this application is deployed on
    pub agent_id: AgentId,
    /// Containers that make up this application
    pub containers: Vec<ContainerId>,
}
