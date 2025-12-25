//! Shared application state for the ROCI server.

use std::collections::HashMap;
use std::sync::Arc;

use tokio::sync::{mpsc, RwLock};

use crate::docker::DockerClient;
use crate::error::RociError;
use crate::types::{Agent, AgentId, ServerMessage};

/// A connected agent with its communication channel.
#[derive(Debug)]
pub struct ConnectedAgent {
    /// The agent's information
    pub agent: Agent,
    /// Channel to send messages to this agent
    pub sender: mpsc::Sender<ServerMessage>,
    /// When the agent last sent a heartbeat
    pub last_heartbeat: std::time::Instant,
}

/// Shared application state for the ROCI server.
pub struct AppState {
    /// Docker client for container operations
    pub docker: DockerClient,
    /// Connected agents indexed by their ID
    pub agents: RwLock<HashMap<AgentId, ConnectedAgent>>,
    /// Server start time
    pub started_at: std::time::Instant,
}

impl AppState {
    /// Create new application state.
    ///
    /// Connects to Docker and initializes all state.
    pub async fn new() -> Result<Self, RociError> {
        let docker = DockerClient::connect().await?;

        Ok(Self {
            docker,
            agents: RwLock::new(HashMap::new()),
            started_at: std::time::Instant::now(),
        })
    }

    /// Create application state with a custom Docker client.
    ///
    /// Useful for testing or custom Docker socket paths.
    pub fn with_docker(docker: DockerClient) -> Self {
        Self {
            docker,
            agents: RwLock::new(HashMap::new()),
            started_at: std::time::Instant::now(),
        }
    }

    /// Get the number of connected agents.
    pub async fn agent_count(&self) -> usize {
        self.agents.read().await.len()
    }

    /// Get server uptime in seconds.
    pub fn uptime_secs(&self) -> u64 {
        self.started_at.elapsed().as_secs()
    }

    /// Register a new agent connection.
    pub async fn register_agent(&self, agent: Agent, sender: mpsc::Sender<ServerMessage>) {
        let id = agent.id.clone();
        let connected = ConnectedAgent {
            agent,
            sender,
            last_heartbeat: std::time::Instant::now(),
        };
        self.agents.write().await.insert(id, connected);
    }

    /// Remove an agent connection.
    pub async fn unregister_agent(&self, id: &AgentId) {
        self.agents.write().await.remove(id);
    }

    /// Update the heartbeat time for an agent.
    pub async fn update_heartbeat(&self, id: &AgentId) {
        if let Some(agent) = self.agents.write().await.get_mut(id) {
            agent.last_heartbeat = std::time::Instant::now();
        }
    }
}

/// Thread-safe wrapper around AppState.
pub type SharedAppState = Arc<AppState>;

/// Create a new shared application state.
pub async fn new_shared_state() -> Result<SharedAppState, RociError> {
    Ok(Arc::new(AppState::new().await?))
}

#[cfg(test)]
mod tests {
    #[test]
    fn test_uptime_calculation() {
        // This is a basic test that doesn't require Docker
        // We can't easily test AppState::new() without Docker available
    }
}
