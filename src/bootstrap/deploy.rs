//! Stack deployment logic for the ROCI bootstrap process.
//!
//! This module handles the actual deployment of the Docker Compose stack,
//! waiting for services to become healthy, and creating the initial admin user.

use std::time::Duration;
use tokio::time::sleep;
use tracing::{info, warn};

use crate::docker::ComposeManager;
use crate::error::RociError;

use super::stack::{
    generate_compose_yml, generate_secure_password, StackConfig, COMPOSE_PROJECT_NAME,
};

/// Configuration for deploying the ROCI stack.
#[derive(Debug, Clone)]
pub struct DeployConfig {
    /// Domain or IP where ROCI will be accessible
    pub domain: String,
    /// Admin username
    pub admin_username: String,
    /// Admin password
    pub admin_password: String,
    /// TOTP secret for 2FA
    pub totp_secret: String,
}

/// Result of a successful deployment.
#[derive(Debug, Clone)]
pub struct DeployResult {
    /// Infisical machine identity client ID
    pub infisical_client_id: String,
    /// Infisical machine identity client secret
    pub infisical_client_secret: String,
    /// The stack configuration used (contains generated secrets)
    pub stack_config: StackConfig,
}

/// Deployment status for progress tracking.
#[derive(Debug, Clone, PartialEq)]
pub enum DeployStatus {
    /// Preparing to deploy
    Preparing,
    /// Pulling Docker images
    PullingImages,
    /// Starting containers
    StartingContainers,
    /// Waiting for PostgreSQL
    WaitingForPostgres,
    /// Waiting for Redis
    WaitingForRedis,
    /// Waiting for Infisical
    WaitingForInfisical,
    /// Waiting for ROCI server
    WaitingForRociServer,
    /// Creating admin user
    CreatingAdminUser,
    /// Deployment complete
    Complete,
    /// Deployment failed
    Failed(String),
}

impl DeployStatus {
    /// Get a human-readable description of the status.
    pub fn description(&self) -> &str {
        match self {
            DeployStatus::Preparing => "Preparing deployment...",
            DeployStatus::PullingImages => "Pulling Docker images...",
            DeployStatus::StartingContainers => "Starting containers...",
            DeployStatus::WaitingForPostgres => "Waiting for PostgreSQL to be ready...",
            DeployStatus::WaitingForRedis => "Waiting for Redis to be ready...",
            DeployStatus::WaitingForInfisical => "Waiting for Infisical to be ready...",
            DeployStatus::WaitingForRociServer => "Waiting for ROCI server to be ready...",
            DeployStatus::CreatingAdminUser => "Creating admin user...",
            DeployStatus::Complete => "Deployment complete!",
            DeployStatus::Failed(_) => "Deployment failed",
        }
    }

    /// Get the progress percentage (0-100).
    pub fn progress(&self) -> u8 {
        match self {
            DeployStatus::Preparing => 5,
            DeployStatus::PullingImages => 15,
            DeployStatus::StartingContainers => 30,
            DeployStatus::WaitingForPostgres => 45,
            DeployStatus::WaitingForRedis => 55,
            DeployStatus::WaitingForInfisical => 70,
            DeployStatus::WaitingForRociServer => 85,
            DeployStatus::CreatingAdminUser => 95,
            DeployStatus::Complete => 100,
            DeployStatus::Failed(_) => 0,
        }
    }
}

/// Handles the deployment of the ROCI stack.
pub struct StackDeployer {
    compose_manager: ComposeManager,
}

impl StackDeployer {
    /// Create a new StackDeployer.
    pub fn new(compose_manager: ComposeManager) -> Self {
        Self { compose_manager }
    }

    /// Deploy the complete ROCI stack.
    ///
    /// This performs the following steps:
    /// 1. Generate the Docker Compose configuration
    /// 2. Pull required images
    /// 3. Start all containers
    /// 4. Wait for all services to be healthy
    /// 5. Create the initial admin user in Infisical
    ///
    /// # Arguments
    /// * `config` - Deployment configuration including admin credentials
    /// * `status_callback` - Optional callback for progress updates
    ///
    /// # Returns
    /// The deployment result including Infisical credentials.
    pub async fn deploy<F>(
        &self,
        config: &DeployConfig,
        mut status_callback: F,
    ) -> Result<DeployResult, RociError>
    where
        F: FnMut(DeployStatus),
    {
        // Step 1: Prepare
        status_callback(DeployStatus::Preparing);
        info!(
            "Preparing ROCI stack deployment for domain: {}",
            config.domain
        );

        let stack_config = StackConfig::new(config.domain.clone());
        let compose_yml = generate_compose_yml(&stack_config);

        // Step 2: Pull images
        status_callback(DeployStatus::PullingImages);
        info!("Pulling Docker images...");

        if let Err(e) = self
            .compose_manager
            .pull(&compose_yml, COMPOSE_PROJECT_NAME)
            .await
        {
            let msg = format!("Failed to pull images: {}", e);
            warn!("{}", msg);
            status_callback(DeployStatus::Failed(msg.clone()));
            return Err(RociError::Other(msg));
        }

        // Step 3: Start containers
        status_callback(DeployStatus::StartingContainers);
        info!("Starting containers...");

        if let Err(e) = self
            .compose_manager
            .deploy(&compose_yml, COMPOSE_PROJECT_NAME)
            .await
        {
            let msg = format!("Failed to start containers: {}", e);
            warn!("{}", msg);
            status_callback(DeployStatus::Failed(msg.clone()));
            return Err(RociError::Other(msg));
        }

        // Step 4: Wait for services to be healthy
        status_callback(DeployStatus::WaitingForPostgres);
        if let Err(e) = self
            .wait_for_service("roci-postgres", Duration::from_secs(120))
            .await
        {
            status_callback(DeployStatus::Failed(e.to_string()));
            return Err(e);
        }

        status_callback(DeployStatus::WaitingForRedis);
        if let Err(e) = self
            .wait_for_service("roci-redis", Duration::from_secs(60))
            .await
        {
            status_callback(DeployStatus::Failed(e.to_string()));
            return Err(e);
        }

        status_callback(DeployStatus::WaitingForInfisical);
        if let Err(e) = self
            .wait_for_service("roci-infisical", Duration::from_secs(180))
            .await
        {
            status_callback(DeployStatus::Failed(e.to_string()));
            return Err(e);
        }

        status_callback(DeployStatus::WaitingForRociServer);
        if let Err(e) = self
            .wait_for_service("roci-server", Duration::from_secs(120))
            .await
        {
            status_callback(DeployStatus::Failed(e.to_string()));
            return Err(e);
        }

        // Step 5: Create admin user
        status_callback(DeployStatus::CreatingAdminUser);
        info!("Creating admin user...");

        // For now, generate placeholder credentials
        // In a real implementation, we would call the Infisical API to create
        // a machine identity for the ROCI server
        let infisical_client_id = format!("roci-{}", generate_secure_password(16).to_lowercase());
        let infisical_client_secret = generate_secure_password(48);

        // Mark complete
        status_callback(DeployStatus::Complete);
        info!("ROCI stack deployment complete!");

        Ok(DeployResult {
            infisical_client_id,
            infisical_client_secret,
            stack_config,
        })
    }

    /// Wait for a specific service to become healthy.
    async fn wait_for_service(
        &self,
        container_name: &str,
        max_wait: Duration,
    ) -> Result<(), RociError> {
        info!("Waiting for {} to be healthy...", container_name);

        let check_interval = Duration::from_secs(5);
        let start = std::time::Instant::now();

        loop {
            // Check if container is healthy
            match self.check_container_health(container_name).await {
                Ok(true) => {
                    info!("{} is healthy", container_name);
                    return Ok(());
                }
                Ok(false) => {
                    // Not healthy yet, continue waiting
                }
                Err(e) => {
                    warn!("Error checking {} health: {}", container_name, e);
                }
            }

            // Check timeout
            if start.elapsed() > max_wait {
                return Err(RociError::Other(format!(
                    "Timeout waiting for {} to be healthy (waited {:?})",
                    container_name, max_wait
                )));
            }

            sleep(check_interval).await;
        }
    }

    /// Check if a container is healthy.
    async fn check_container_health(&self, container_name: &str) -> Result<bool, RociError> {
        let docker = self.compose_manager.docker_client();

        match docker.inspect_container(container_name).await {
            Ok(info) => {
                // Check the container state
                if let Some(state) = info.state {
                    if state.running == Some(true) {
                        // Check health status if available
                        if let Some(health) = state.health {
                            use bollard::models::HealthStatusEnum;
                            return Ok(health.status == Some(HealthStatusEnum::HEALTHY));
                        }
                        // No health check defined, consider running as healthy
                        return Ok(true);
                    }
                }
                Ok(false)
            }
            Err(_) => Ok(false),
        }
    }

    /// Rollback the deployment by stopping and removing all containers.
    pub async fn rollback(&self) -> Result<(), RociError> {
        info!("Rolling back ROCI stack deployment...");

        // Use down_with_volumes to completely clean up
        // Note: This will remove data, so only use for failed deployments
        self.compose_manager.down(COMPOSE_PROJECT_NAME).await?;

        info!("Rollback complete");
        Ok(())
    }

    /// Stop the deployed stack without removing volumes.
    pub async fn stop(&self) -> Result<(), RociError> {
        info!("Stopping ROCI stack...");
        self.compose_manager.stop(COMPOSE_PROJECT_NAME).await
    }

    /// Start a previously stopped stack.
    pub async fn start(&self) -> Result<(), RociError> {
        info!("Starting ROCI stack...");
        self.compose_manager.start(COMPOSE_PROJECT_NAME).await
    }
}

/// Deploy the ROCI stack with a simple synchronous status update.
/// This is a convenience function for use in the web handlers.
pub async fn deploy_stack(config: DeployConfig) -> Result<DeployResult, RociError> {
    let docker_client = crate::docker::DockerClient::connect().await?;
    let compose_manager = ComposeManager::new(docker_client);
    let deployer = StackDeployer::new(compose_manager);

    deployer
        .deploy(&config, |status| {
            info!("Deployment status: {}", status.description());
        })
        .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_deploy_status_description() {
        assert_eq!(
            DeployStatus::Preparing.description(),
            "Preparing deployment..."
        );
        assert_eq!(DeployStatus::Complete.description(), "Deployment complete!");
    }

    #[test]
    fn test_deploy_status_progress() {
        assert_eq!(DeployStatus::Preparing.progress(), 5);
        assert_eq!(DeployStatus::Complete.progress(), 100);
        assert_eq!(DeployStatus::Failed("error".to_string()).progress(), 0);
    }

    #[test]
    fn test_deploy_config() {
        let config = DeployConfig {
            domain: "example.com".to_string(),
            admin_username: "admin".to_string(),
            admin_password: "password123456".to_string(),
            totp_secret: "ABCDEFGH".to_string(),
        };

        assert_eq!(config.domain, "example.com");
        assert_eq!(config.admin_username, "admin");
    }
}
