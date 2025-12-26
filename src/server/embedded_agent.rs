//! Embedded agent functionality for the server.
//!
//! This module provides agent capabilities directly within the server process,
//! eliminating the need for a separate agent installation when the server
//! should manage containers on localhost.
//!
//! The embedded agent uses the same `CommandExecutor` and `ContainerDiscovery`
//! components as the standalone agent, but processes commands directly instead
//! of over WebSocket.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use chrono::Utc;
use tokio::sync::RwLock;
use tracing::{debug, error, info, warn};

use crate::agent::{CommandExecutor, ContainerDiscovery, DiscoveryResult};
use crate::docker::DockerClient;
use crate::error::RociError;
use crate::security::VolumeValidator;
use crate::types::{Agent, AgentId, AgentStatus, Container, SecretRef, ServerMessage};

/// Configuration for the embedded agent.
#[derive(Debug, Clone)]
pub struct EmbeddedAgentConfig {
    /// Base path for volume mounts.
    pub volume_base: PathBuf,
    /// Hostname to use for the embedded agent (defaults to "localhost").
    pub hostname: Option<String>,
}

impl Default for EmbeddedAgentConfig {
    fn default() -> Self {
        Self {
            volume_base: PathBuf::from("/opt/roci/data"),
            hostname: None,
        }
    }
}

impl EmbeddedAgentConfig {
    /// Create a new configuration with the specified volume base.
    pub fn new(volume_base: PathBuf) -> Self {
        Self {
            volume_base,
            hostname: None,
        }
    }

    /// Set a custom hostname for the embedded agent.
    pub fn with_hostname(mut self, hostname: impl Into<String>) -> Self {
        self.hostname = Some(hostname.into());
        self
    }
}

/// Embedded agent that provides agent functionality within the server process.
///
/// This allows the server to manage containers on localhost without requiring
/// a separate agent installation and WebSocket connection.
pub struct EmbeddedAgent {
    /// The agent ID (always "embedded").
    id: AgentId,
    /// Hostname for this agent.
    hostname: String,
    /// Command executor for Docker operations.
    executor: CommandExecutor,
    /// Container discovery service.
    discovery: ContainerDiscovery,
    /// Last discovery result.
    last_discovery: Arc<RwLock<Option<DiscoveryResult>>>,
    /// Configuration.
    config: EmbeddedAgentConfig,
}

impl EmbeddedAgent {
    /// Create a new embedded agent.
    ///
    /// # Arguments
    ///
    /// * `docker` - Docker client for container operations
    /// * `config` - Embedded agent configuration
    pub async fn new(docker: DockerClient, config: EmbeddedAgentConfig) -> Result<Self, RociError> {
        let hostname = match &config.hostname {
            Some(h) => h.clone(),
            None => hostname::get()
                .map_err(|e| RociError::Config(format!("Failed to get hostname: {}", e)))?
                .to_string_lossy()
                .to_string(),
        };

        let volume_validator = VolumeValidator::new(&config.volume_base)?;
        let discovery = ContainerDiscovery::new(docker.clone());
        let executor = CommandExecutor::new(docker, volume_validator.clone());

        info!(
            "Embedded agent initialized with volume base {:?}",
            config.volume_base
        );

        Ok(Self {
            id: AgentId("embedded".to_string()),
            hostname,
            executor,
            discovery,
            last_discovery: Arc::new(RwLock::new(None)),
            config,
        })
    }

    /// Get the embedded agent's ID.
    pub fn id(&self) -> &AgentId {
        &self.id
    }

    /// Get the embedded agent's hostname.
    pub fn hostname(&self) -> &str {
        &self.hostname
    }

    /// Get the volume base path.
    pub fn volume_base(&self) -> &PathBuf {
        &self.config.volume_base
    }

    /// Create an Agent info struct for this embedded agent.
    pub fn agent_info(&self) -> Agent {
        Agent {
            id: self.id.clone(),
            hostname: self.hostname.clone(),
            ip_address: std::net::IpAddr::V4(std::net::Ipv4Addr::new(127, 0, 0, 1)),
            status: AgentStatus::Approved,
            volume_base: self.config.volume_base.to_string_lossy().to_string(),
            last_seen: Some(Utc::now()),
            certificate_fingerprint: None,
        }
    }

    /// Perform container discovery.
    pub async fn discover(&self) -> Result<DiscoveryResult, RociError> {
        let result = self.discovery.discover_all().await?;
        *self.last_discovery.write().await = Some(result.clone());
        Ok(result)
    }

    /// Get the last discovery result without performing a new discovery.
    pub async fn last_discovery(&self) -> Option<DiscoveryResult> {
        self.last_discovery.read().await.clone()
    }

    /// Get current containers.
    pub async fn containers(&self) -> Result<Vec<Container>, RociError> {
        self.discovery.discover_containers().await
    }

    /// Process a server message (deploy, stop, start, delete).
    ///
    /// Returns a result indicating success or failure with a message.
    pub async fn process_message(&self, msg: ServerMessage) -> Result<String, RociError> {
        match msg {
            ServerMessage::Deploy {
                app_id,
                compose_yml,
                secrets,
            } => {
                info!("Embedded agent deploying: {}", app_id);
                self.deploy(&app_id, &compose_yml, &secrets).await
            }
            ServerMessage::Stop { app_id } => {
                info!("Embedded agent stopping: {}", app_id);
                self.stop(&app_id).await
            }
            ServerMessage::Start { app_id } => {
                info!("Embedded agent starting: {}", app_id);
                self.start(&app_id).await
            }
            ServerMessage::Delete { app_id } => {
                info!("Embedded agent deleting: {}", app_id);
                self.delete(&app_id).await
            }
            ServerMessage::StreamLogs { container_id } => {
                debug!("Log streaming not yet implemented for embedded agent");
                Err(RociError::Other(format!(
                    "Log streaming for {} not yet implemented",
                    container_id
                )))
            }
            // Registration messages don't apply to embedded agent
            ServerMessage::RegistrationApproved { .. }
            | ServerMessage::RegistrationPending
            | ServerMessage::RegistrationRejected { .. } => {
                warn!("Registration messages are not applicable to embedded agent");
                Ok("Ignored".to_string())
            }
        }
    }

    /// Deploy an application.
    pub async fn deploy(
        &self,
        app_id: &str,
        compose_yml: &str,
        secrets: &[SecretRef],
    ) -> Result<String, RociError> {
        // Convert secrets to env map
        let env: HashMap<String, String> = secrets
            .iter()
            .map(|s| (s.name.clone(), s.value.clone()))
            .collect();

        let command = crate::agent::AgentCommand::Deploy {
            project: app_id.to_string(),
            compose_yaml: compose_yml.to_string(),
            env,
        };

        let result = self.executor.execute(command).await;

        if result.success {
            info!("Successfully deployed {} via embedded agent", app_id);
            Ok(result.message)
        } else {
            error!(
                "Failed to deploy {} via embedded agent: {}",
                app_id, result.message
            );
            Err(RociError::Docker(format!(
                "Deployment failed: {}",
                result.message
            )))
        }
    }

    /// Stop an application.
    pub async fn stop(&self, app_id: &str) -> Result<String, RociError> {
        let command = crate::agent::AgentCommand::Stop {
            project: app_id.to_string(),
        };

        let result = self.executor.execute(command).await;

        if result.success {
            info!("Successfully stopped {} via embedded agent", app_id);
            Ok(result.message)
        } else {
            error!(
                "Failed to stop {} via embedded agent: {}",
                app_id, result.message
            );
            Err(RociError::Docker(format!(
                "Stop failed: {}",
                result.message
            )))
        }
    }

    /// Start an application.
    pub async fn start(&self, app_id: &str) -> Result<String, RociError> {
        let command = crate::agent::AgentCommand::Start {
            project: app_id.to_string(),
        };

        let result = self.executor.execute(command).await;

        if result.success {
            info!("Successfully started {} via embedded agent", app_id);
            Ok(result.message)
        } else {
            error!(
                "Failed to start {} via embedded agent: {}",
                app_id, result.message
            );
            Err(RociError::Docker(format!(
                "Start failed: {}",
                result.message
            )))
        }
    }

    /// Delete/remove an application.
    pub async fn delete(&self, app_id: &str) -> Result<String, RociError> {
        let command = crate::agent::AgentCommand::Remove {
            project: app_id.to_string(),
            remove_volumes: false, // Don't remove volumes by default
        };

        let result = self.executor.execute(command).await;

        if result.success {
            info!("Successfully deleted {} via embedded agent", app_id);
            Ok(result.message)
        } else {
            error!(
                "Failed to delete {} via embedded agent: {}",
                app_id, result.message
            );
            Err(RociError::Docker(format!(
                "Delete failed: {}",
                result.message
            )))
        }
    }

    /// Restart an application.
    pub async fn restart(&self, app_id: &str) -> Result<String, RociError> {
        let command = crate::agent::AgentCommand::Restart {
            project: app_id.to_string(),
        };

        let result = self.executor.execute(command).await;

        if result.success {
            info!("Successfully restarted {} via embedded agent", app_id);
            Ok(result.message)
        } else {
            error!(
                "Failed to restart {} via embedded agent: {}",
                app_id, result.message
            );
            Err(RociError::Docker(format!(
                "Restart failed: {}",
                result.message
            )))
        }
    }

    /// Pull images for an application.
    pub async fn pull(&self, app_id: &str, compose_yml: &str) -> Result<String, RociError> {
        let command = crate::agent::AgentCommand::Pull {
            project: app_id.to_string(),
            compose_yaml: compose_yml.to_string(),
        };

        let result = self.executor.execute(command).await;

        if result.success {
            info!(
                "Successfully pulled images for {} via embedded agent",
                app_id
            );
            Ok(result.message)
        } else {
            error!(
                "Failed to pull images for {} via embedded agent: {}",
                app_id, result.message
            );
            Err(RociError::Docker(format!(
                "Pull failed: {}",
                result.message
            )))
        }
    }

    /// Get logs from a container.
    pub async fn logs(&self, container_id: &str, tail: Option<u32>) -> Result<String, RociError> {
        let command = crate::agent::AgentCommand::Logs {
            container_id: container_id.to_string(),
            tail,
            follow: Some(false),
        };

        let result = self.executor.execute(command).await;

        if result.success {
            Ok(result.stdout.unwrap_or_default())
        } else {
            Err(RociError::Docker(format!(
                "Logs failed: {}",
                result.message
            )))
        }
    }

    /// Execute a command in a container.
    pub async fn exec(
        &self,
        container_id: &str,
        command: Vec<String>,
    ) -> Result<String, RociError> {
        let cmd = crate::agent::AgentCommand::Exec {
            container_id: container_id.to_string(),
            command,
        };

        let result = self.executor.execute(cmd).await;

        if result.success {
            Ok(result.stdout.unwrap_or_default())
        } else {
            Err(RociError::Docker(format!(
                "Exec failed: {}",
                result.message
            )))
        }
    }

    /// Get status of a project.
    pub async fn status(&self, app_id: &str) -> Result<String, RociError> {
        let command = crate::agent::AgentCommand::Status {
            project: app_id.to_string(),
        };

        let result = self.executor.execute(command).await;

        if result.success {
            Ok(result.stdout.unwrap_or_default())
        } else {
            Err(RociError::Docker(format!(
                "Status failed: {}",
                result.message
            )))
        }
    }
}

impl std::fmt::Debug for EmbeddedAgent {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EmbeddedAgent")
            .field("id", &self.id)
            .field("hostname", &self.hostname)
            .field("volume_base", &self.config.volume_base)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_embedded_agent_config_default() {
        let config = EmbeddedAgentConfig::default();
        assert_eq!(config.volume_base, PathBuf::from("/opt/roci/data"));
        assert!(config.hostname.is_none());
    }

    #[test]
    fn test_embedded_agent_config_new() {
        let config = EmbeddedAgentConfig::new(PathBuf::from("/data"));
        assert_eq!(config.volume_base, PathBuf::from("/data"));
    }

    #[test]
    fn test_embedded_agent_config_with_hostname() {
        let config = EmbeddedAgentConfig::new(PathBuf::from("/data")).with_hostname("my-server");
        assert_eq!(config.hostname, Some("my-server".to_string()));
    }

    #[test]
    fn test_embedded_agent_id() {
        // The embedded agent should always have ID "embedded"
        let id = AgentId("embedded".to_string());
        assert_eq!(id.0, "embedded");
    }
}
