//! WebSocket message types for agent-server communication.
//!
//! These messages are sent over the WebSocket connection between
//! agents and the ROCI server.

use std::net::IpAddr;

use serde::{Deserialize, Serialize};

use super::agent::AgentId;
use super::container::Container;

/// Messages sent from an agent to the server
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentMessage {
    /// Periodic heartbeat with current container state
    Heartbeat {
        /// All containers on this agent
        containers: Vec<Container>,
    },

    /// Result of a deployment operation
    DeployResult {
        /// Application ID that was deployed
        app_id: String,
        /// Whether the deployment succeeded
        success: bool,
        /// Error message if deployment failed
        error: Option<String>,
    },

    /// A line of log output from a container
    LogStream {
        /// Container the log is from
        container_id: String,
        /// Log line content
        line: String,
    },

    /// Request to register this agent with the server
    RegistrationRequest {
        /// Hostname of this agent
        hostname: String,
        /// IP address of this agent
        ip_address: IpAddr,
        /// Base path for volumes on this agent
        volume_base: String,
        /// Optional TOTP code for registration
        totp: Option<String>,
    },
}

/// Messages sent from the server to an agent
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    /// Deploy an application
    Deploy {
        /// Application ID
        app_id: String,
        /// Docker Compose YAML content
        compose_yml: String,
        /// Secrets to inject
        secrets: Vec<SecretRef>,
    },

    /// Stop an application
    Stop {
        /// Application ID to stop
        app_id: String,
    },

    /// Start a stopped application
    Start {
        /// Application ID to start
        app_id: String,
    },

    /// Delete an application
    Delete {
        /// Application ID to delete
        app_id: String,
    },

    /// Start streaming logs from a container
    StreamLogs {
        /// Container ID to stream logs from
        container_id: String,
    },

    /// Agent registration was approved
    RegistrationApproved {
        /// Assigned agent ID
        agent_id: AgentId,
        /// Signed certificate for mTLS
        certificate: String,
    },

    /// Agent registration is pending manual approval
    RegistrationPending,

    /// Agent registration was rejected
    RegistrationRejected {
        /// Reason for rejection
        reason: String,
    },
}

/// Reference to a secret for deployment
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecretRef {
    /// Name of the secret
    pub name: String,
    /// Value of the secret
    pub value: String,
}
