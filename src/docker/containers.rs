//! Container operations for ROCI.
//!
//! Provides methods for listing, inspecting, starting, stopping containers,
//! and streaming logs.

use std::collections::HashMap;
use std::pin::Pin;

use bollard::container::{
    InspectContainerOptions, ListContainersOptions, LogsOptions, StartContainerOptions,
    StopContainerOptions,
};
use futures::{Stream, StreamExt};

use crate::error::RociError;
use crate::types::container::{Container, ContainerId, ContainerState};

use super::client::DockerClient;

/// Label used by Docker Compose to identify the project name
const COMPOSE_PROJECT_LABEL: &str = "com.docker.compose.project";

impl DockerClient {
    /// List all containers (running and stopped).
    ///
    /// Returns containers with their current state, including compose project
    /// information if available.
    pub async fn list_containers(&self) -> Result<Vec<Container>, RociError> {
        let options = ListContainersOptions::<String> {
            all: true,
            ..Default::default()
        };

        let containers = self
            .inner
            .list_containers(Some(options))
            .await
            .map_err(|e| RociError::Docker(format!("Failed to list containers: {}", e)))?;

        let mut result = Vec::with_capacity(containers.len());

        for container in containers {
            let id = container
                .id
                .clone()
                .unwrap_or_else(|| "unknown".to_string());

            let name = container
                .names
                .as_ref()
                .and_then(|names| names.first())
                .map(|n| n.trim_start_matches('/').to_string())
                .unwrap_or_else(|| "unknown".to_string());

            let image = container
                .image
                .clone()
                .unwrap_or_else(|| "unknown".to_string());

            let state = Self::convert_container_state(
                container.state.as_deref(),
                container.status.as_deref(),
            );

            let labels = container.labels.clone().unwrap_or_default();

            let compose_project = labels.get(COMPOSE_PROJECT_LABEL).cloned();

            result.push(Container {
                id: ContainerId(id),
                name,
                image,
                state,
                compose_project,
                labels,
            });
        }

        Ok(result)
    }

    /// Inspect a container and return the raw bollard response.
    ///
    /// This is useful for checking health status and other low-level details.
    ///
    /// # Errors
    ///
    /// Returns `ContainerNotFound` if the container does not exist.
    pub async fn inspect_container(
        &self,
        id: &str,
    ) -> Result<bollard::models::ContainerInspectResponse, RociError> {
        let options = InspectContainerOptions { size: false };

        self.inner
            .inspect_container(id, Some(options))
            .await
            .map_err(|e| match e {
                bollard::errors::Error::DockerResponseServerError {
                    status_code: 404, ..
                } => RociError::ContainerNotFound(id.to_string()),
                _ => RociError::Docker(format!("Failed to inspect container {}: {}", id, e)),
            })
    }

    /// Get a single container by ID.
    ///
    /// # Errors
    ///
    /// Returns `ContainerNotFound` if the container does not exist.
    pub async fn get_container(&self, id: &str) -> Result<Container, RociError> {
        let info = self.inspect_container(id).await?;

        let container_id = info.id.clone().unwrap_or_else(|| id.to_string());

        let name = info
            .name
            .as_ref()
            .map(|n| n.trim_start_matches('/').to_string())
            .unwrap_or_else(|| "unknown".to_string());

        let image = info
            .config
            .as_ref()
            .and_then(|c| c.image.clone())
            .unwrap_or_else(|| "unknown".to_string());

        let state = if let Some(state) = &info.state {
            Self::convert_inspect_state(state)
        } else {
            ContainerState::Dead
        };

        let labels = info
            .config
            .as_ref()
            .and_then(|c| c.labels.clone())
            .unwrap_or_default();

        let compose_project = labels.get(COMPOSE_PROJECT_LABEL).cloned();

        Ok(Container {
            id: ContainerId(container_id),
            name,
            image,
            state,
            compose_project,
            labels,
        })
    }

    /// Start a container.
    ///
    /// # Errors
    ///
    /// Returns an error if the container cannot be started.
    pub async fn start_container(&self, id: &str) -> Result<(), RociError> {
        self.inner
            .start_container(id, None::<StartContainerOptions<String>>)
            .await
            .map_err(|e| match e {
                bollard::errors::Error::DockerResponseServerError {
                    status_code: 404, ..
                } => RociError::ContainerNotFound(id.to_string()),
                _ => RociError::Docker(format!("Failed to start container {}: {}", id, e)),
            })?;

        Ok(())
    }

    /// Stop a container.
    ///
    /// Uses a 10 second timeout before force killing.
    ///
    /// # Errors
    ///
    /// Returns an error if the container cannot be stopped.
    pub async fn stop_container(&self, id: &str) -> Result<(), RociError> {
        let options = StopContainerOptions { t: 10 };

        self.inner
            .stop_container(id, Some(options))
            .await
            .map_err(|e| match e {
                bollard::errors::Error::DockerResponseServerError {
                    status_code: 404, ..
                } => RociError::ContainerNotFound(id.to_string()),
                bollard::errors::Error::DockerResponseServerError {
                    status_code: 304, ..
                } => {
                    // Container already stopped, not an error
                    RociError::Docker("Container already stopped".to_string())
                }
                _ => RociError::Docker(format!("Failed to stop container {}: {}", id, e)),
            })?;

        Ok(())
    }

    /// Restart a container.
    ///
    /// # Errors
    ///
    /// Returns an error if the container cannot be restarted.
    pub async fn restart_container(&self, id: &str) -> Result<(), RociError> {
        self.inner
            .restart_container(id, None)
            .await
            .map_err(|e| match e {
                bollard::errors::Error::DockerResponseServerError {
                    status_code: 404, ..
                } => RociError::ContainerNotFound(id.to_string()),
                _ => RociError::Docker(format!("Failed to restart container {}: {}", id, e)),
            })?;

        Ok(())
    }

    /// Stream logs from a container.
    ///
    /// Returns a stream of log lines (combined stdout and stderr).
    pub async fn stream_logs(
        &self,
        id: &str,
    ) -> Result<Pin<Box<dyn Stream<Item = String> + Send>>, RociError> {
        let options = LogsOptions::<String> {
            follow: true,
            stdout: true,
            stderr: true,
            tail: "100".to_string(),
            ..Default::default()
        };

        let stream = self.inner.logs(id, Some(options));

        let log_stream = stream.filter_map(|result| async move {
            match result {
                Ok(output) => Some(output.to_string()),
                Err(_) => None,
            }
        });

        Ok(Box::pin(log_stream))
    }

    /// Get logs from a container (non-streaming).
    ///
    /// Returns the last `tail` lines of logs.
    pub async fn get_logs(&self, id: &str, tail: usize) -> Result<Vec<String>, RociError> {
        let options = LogsOptions::<String> {
            follow: false,
            stdout: true,
            stderr: true,
            tail: tail.to_string(),
            ..Default::default()
        };

        let stream = self.inner.logs(id, Some(options));

        let logs: Vec<String> = stream
            .filter_map(|result| async move {
                match result {
                    Ok(output) => Some(output.to_string()),
                    Err(_) => None,
                }
            })
            .collect()
            .await;

        Ok(logs)
    }

    /// Convert bollard container state string to our ContainerState enum.
    fn convert_container_state(state: Option<&str>, status: Option<&str>) -> ContainerState {
        match state {
            Some("running") => ContainerState::Running,
            Some("paused") => ContainerState::Paused,
            Some("restarting") => ContainerState::Restarting,
            Some("dead") => ContainerState::Dead,
            Some("created") | Some("removing") => ContainerState::Stopped,
            Some("exited") => {
                // Try to extract exit code from status string
                // Status looks like "Exited (137) 2 hours ago"
                let code = status
                    .and_then(|s| {
                        s.strip_prefix("Exited (")
                            .and_then(|s| s.split(')').next())
                            .and_then(|s| s.parse::<i32>().ok())
                    })
                    .unwrap_or(0);
                ContainerState::Exited { code }
            }
            _ => ContainerState::Dead,
        }
    }

    /// Convert bollard inspect state to our ContainerState enum.
    fn convert_inspect_state(state: &bollard::models::ContainerState) -> ContainerState {
        if state.running.unwrap_or(false) {
            ContainerState::Running
        } else if state.paused.unwrap_or(false) {
            ContainerState::Paused
        } else if state.restarting.unwrap_or(false) {
            ContainerState::Restarting
        } else if state.dead.unwrap_or(false) {
            ContainerState::Dead
        } else if state.status == Some(bollard::models::ContainerStateStatusEnum::EXITED) {
            ContainerState::Exited {
                code: state.exit_code.unwrap_or(0) as i32,
            }
        } else {
            ContainerState::Stopped
        }
    }

    /// Group containers by their compose project.
    ///
    /// Returns a map where the key is the compose project name (or None for
    /// standalone containers) and the value is a list of containers.
    pub fn group_by_compose_project(
        containers: &[Container],
    ) -> HashMap<Option<String>, Vec<&Container>> {
        let mut groups: HashMap<Option<String>, Vec<&Container>> = HashMap::new();

        for container in containers {
            groups
                .entry(container.compose_project.clone())
                .or_default()
                .push(container);
        }

        groups
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_convert_container_state_running() {
        let state = DockerClient::convert_container_state(Some("running"), None);
        assert!(matches!(state, ContainerState::Running));
    }

    #[test]
    fn test_convert_container_state_exited_with_code() {
        let state =
            DockerClient::convert_container_state(Some("exited"), Some("Exited (137) 2 hours ago"));
        match state {
            ContainerState::Exited { code } => assert_eq!(code, 137),
            _ => panic!("Expected Exited state"),
        }
    }

    #[test]
    fn test_convert_container_state_exited_zero() {
        let state =
            DockerClient::convert_container_state(Some("exited"), Some("Exited (0) 5 minutes ago"));
        match state {
            ContainerState::Exited { code } => assert_eq!(code, 0),
            _ => panic!("Expected Exited state"),
        }
    }

    #[test]
    fn test_convert_container_state_paused() {
        let state = DockerClient::convert_container_state(Some("paused"), None);
        assert!(matches!(state, ContainerState::Paused));
    }

    #[test]
    fn test_convert_container_state_restarting() {
        let state = DockerClient::convert_container_state(Some("restarting"), None);
        assert!(matches!(state, ContainerState::Restarting));
    }

    #[test]
    fn test_convert_container_state_dead() {
        let state = DockerClient::convert_container_state(Some("dead"), None);
        assert!(matches!(state, ContainerState::Dead));
    }

    #[test]
    fn test_convert_container_state_unknown() {
        let state = DockerClient::convert_container_state(Some("unknown_state"), None);
        assert!(matches!(state, ContainerState::Dead));
    }

    #[test]
    fn test_group_by_compose_project() {
        let containers = vec![
            Container {
                id: ContainerId("1".to_string()),
                name: "app_web_1".to_string(),
                image: "nginx".to_string(),
                state: ContainerState::Running,
                compose_project: Some("app".to_string()),
                labels: HashMap::new(),
            },
            Container {
                id: ContainerId("2".to_string()),
                name: "app_db_1".to_string(),
                image: "postgres".to_string(),
                state: ContainerState::Running,
                compose_project: Some("app".to_string()),
                labels: HashMap::new(),
            },
            Container {
                id: ContainerId("3".to_string()),
                name: "standalone".to_string(),
                image: "redis".to_string(),
                state: ContainerState::Running,
                compose_project: None,
                labels: HashMap::new(),
            },
        ];

        let groups = DockerClient::group_by_compose_project(&containers);

        assert_eq!(groups.len(), 2);
        assert_eq!(groups.get(&Some("app".to_string())).unwrap().len(), 2);
        assert_eq!(groups.get(&None).unwrap().len(), 1);
    }
}
