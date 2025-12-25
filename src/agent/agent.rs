//! Main agent struct and lifecycle management.
//!
//! The Agent is the core component that coordinates container discovery,
//! server connection, and command execution.

use std::sync::Arc;
use std::time::Duration;

use tokio::sync::RwLock;
use tracing::{debug, error, info, warn};

use crate::config::AgentConfig;
use crate::docker::DockerClient;
use crate::error::RociError;
use crate::security::VolumeValidator;

use super::connection::{RegistrationResponse, ServerConnection};
use super::discovery::{ContainerDiscovery, DiscoveryResult};
use super::executor::CommandExecutor;

/// Agent state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentState {
    /// Agent is starting up.
    Starting,
    /// Agent is connecting to the server.
    Connecting,
    /// Agent is waiting for approval.
    PendingApproval,
    /// Agent is connected and running.
    Running,
    /// Agent is reconnecting after a disconnect.
    Reconnecting,
    /// Agent is shutting down.
    Stopping,
    /// Agent has stopped.
    Stopped,
}

/// The agent instance.
pub struct Agent {
    /// Agent configuration.
    config: AgentConfig,
    /// Docker client.
    docker: DockerClient,
    /// Container discovery service.
    discovery: ContainerDiscovery,
    /// Volume validator for path security.
    volume_validator: VolumeValidator,
    /// Current agent state.
    state: Arc<RwLock<AgentState>>,
    /// Latest discovery result.
    last_discovery: Arc<RwLock<Option<DiscoveryResult>>>,
}

impl Agent {
    /// Create a new agent instance.
    pub async fn new(config: AgentConfig) -> Result<Self, RociError> {
        info!("Initializing agent...");

        // Connect to Docker
        let docker = DockerClient::connect().await?;
        let version = docker.version().await?;
        info!(
            "Connected to Docker {} (API {})",
            version.version, version.api_version
        );

        // Create discovery service
        let discovery = ContainerDiscovery::new(docker.clone());

        // Create volume validator
        let volume_validator = VolumeValidator::new(config.volume_base.clone())?;

        Ok(Self {
            config,
            docker,
            discovery,
            volume_validator,
            state: Arc::new(RwLock::new(AgentState::Starting)),
            last_discovery: Arc::new(RwLock::new(None)),
        })
    }

    /// Get the current agent state.
    pub async fn state(&self) -> AgentState {
        self.state.read().await.clone()
    }

    /// Set the agent state.
    async fn set_state(&self, state: AgentState) {
        let mut current = self.state.write().await;
        debug!("Agent state: {:?} -> {:?}", *current, state);
        *current = state;
    }

    /// Get the latest discovery result.
    pub async fn last_discovery(&self) -> Option<DiscoveryResult> {
        self.last_discovery.read().await.clone()
    }

    /// Perform initial container discovery.
    pub async fn discover(&self) -> Result<DiscoveryResult, RociError> {
        info!("Discovering containers...");

        let result = self.discovery.discover_all().await?;

        info!(
            "Discovered {} containers ({} managed, {} unmanaged), {} networks, {} volumes, {} images",
            result.containers.len(),
            result.managed_count(),
            result.unmanaged_count(),
            result.networks.len(),
            result.volumes.len(),
            result.images.len()
        );

        // Store the result
        {
            let mut last = self.last_discovery.write().await;
            *last = Some(result.clone());
        }

        Ok(result)
    }

    /// Run the agent.
    ///
    /// This is the main agent loop that:
    /// 1. Performs initial discovery
    /// 2. Connects to the server
    /// 3. Sends heartbeats with container state
    /// 4. Handles commands from the server
    pub async fn run(&self) -> Result<(), RociError> {
        self.set_state(AgentState::Starting).await;

        // Perform initial discovery
        let discovery_result = self.discover().await?;

        // Connect to the server
        self.set_state(AgentState::Connecting).await;
        info!("Connecting to server at {}", self.config.server_url);

        let mut connection = ServerConnection::new(
            self.config.server_url.clone(),
            self.config.totp.clone(),
        );

        // Set volume base for registration
        connection.set_volume_base(self.config.volume_base.to_string_lossy().to_string());

        // Create command executor
        let executor = CommandExecutor::new(
            self.docker.clone(),
            self.volume_validator.clone(),
        );

        // Connect to the server (with automatic retry)
        connection.connect().await?;
        info!("Connected to server");

        // Send initial registration with discovery data
        match connection.register(&discovery_result).await? {
            RegistrationResponse::Approved { agent_id, .. } => {
                info!("Agent approved with ID: {}", agent_id);
            }
            RegistrationResponse::Pending => {
                self.set_state(AgentState::PendingApproval).await;
                warn!("Agent is pending approval. Waiting for server approval...");

                // Wait for approval
                let agent_id = connection.wait_for_approval().await?;
                info!("Agent approved with ID: {}", agent_id);
            }
        }

        self.set_state(AgentState::Running).await;
        info!("Agent is running");

        // Main agent loop
        let heartbeat_interval = Duration::from_secs(30);
        let mut heartbeat_timer = tokio::time::interval(heartbeat_interval);

        loop {
            tokio::select! {
                // Heartbeat timer
                _ = heartbeat_timer.tick() => {
                    // Refresh discovery
                    match self.discover().await {
                        Ok(result) => {
                            if let Err(e) = connection.heartbeat(&result).await {
                                warn!("Failed to send heartbeat: {}", e);
                                // Try to reconnect
                                self.set_state(AgentState::Reconnecting).await;
                                if let Err(e) = connection.reconnect().await {
                                    error!("Failed to reconnect: {}", e);
                                    break;
                                }
                                self.set_state(AgentState::Running).await;
                            }
                        }
                        Err(e) => {
                            warn!("Discovery failed: {}", e);
                        }
                    }
                }

                // Incoming commands
                command = connection.recv_command() => {
                    match command {
                        Ok(Some((command_id, cmd))) => {
                            debug!("Received command {}: {:?}", command_id, cmd);
                            let result = executor.execute(cmd).await;
                            if let Err(e) = connection.send_result(command_id, result).await {
                                warn!("Failed to send command result: {}", e);
                            }
                        }
                        Ok(None) => {
                            // No command received (timeout), continue
                        }
                        Err(e) => {
                            error!("Error receiving command: {}", e);
                            // Try to reconnect
                            self.set_state(AgentState::Reconnecting).await;
                            if let Err(e) = connection.reconnect().await {
                                error!("Failed to reconnect: {}", e);
                                break;
                            }
                            self.set_state(AgentState::Running).await;
                        }
                    }
                }
            }
        }

        self.set_state(AgentState::Stopped).await;
        Ok(())
    }

    /// Shutdown the agent gracefully.
    pub async fn shutdown(&self) {
        info!("Shutting down agent...");
        self.set_state(AgentState::Stopping).await;
        // Allow cleanup tasks to run
        tokio::time::sleep(Duration::from_millis(100)).await;
        self.set_state(AgentState::Stopped).await;
        info!("Agent stopped");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_agent_state_transitions() {
        // Just verify state variants exist
        let states = vec![
            AgentState::Starting,
            AgentState::Connecting,
            AgentState::PendingApproval,
            AgentState::Running,
            AgentState::Reconnecting,
            AgentState::Stopping,
            AgentState::Stopped,
        ];

        assert_eq!(states.len(), 7);
    }
}
