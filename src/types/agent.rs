//! Agent-related types for ROCI.
//!
//! Agents are Docker hosts that connect to the ROCI server and manage
//! local containers.

use std::net::IpAddr;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Unique identifier for an agent
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct AgentId(pub String);

impl std::fmt::Display for AgentId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0)
    }
}

/// Status of an agent in the system
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AgentStatus {
    /// Agent has connected but not yet approved
    Pending,
    /// Agent has been approved and is active
    Approved,
    /// Agent registration was rejected
    Rejected,
    /// Agent was approved but is currently disconnected
    Disconnected,
}

impl AgentStatus {
    /// Get the string representation for database storage.
    pub fn as_str(&self) -> &'static str {
        match self {
            AgentStatus::Pending => "pending",
            AgentStatus::Approved => "approved",
            AgentStatus::Rejected => "rejected",
            AgentStatus::Disconnected => "disconnected",
        }
    }

    /// Parse from a database string.
    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "pending" => Some(AgentStatus::Pending),
            "approved" => Some(AgentStatus::Approved),
            "rejected" => Some(AgentStatus::Rejected),
            "disconnected" => Some(AgentStatus::Disconnected),
            _ => None,
        }
    }
}

/// An agent (Docker host) in the ROCI system
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Agent {
    /// Unique identifier
    pub id: AgentId,
    /// Hostname of the agent machine
    pub hostname: String,
    /// IP address the agent connected from
    pub ip_address: IpAddr,
    /// Current status of the agent
    pub status: AgentStatus,
    /// Base path for volume mounts on this agent
    pub volume_base: String,
    /// Last time a heartbeat was received
    pub last_seen: Option<DateTime<Utc>>,
    /// Fingerprint of the agent's mTLS certificate
    pub certificate_fingerprint: Option<String>,
}
