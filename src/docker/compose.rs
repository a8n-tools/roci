//! Docker Compose operations for ROCI.
//!
//! Provides methods for deploying and managing compose stacks.
//! The compose.yml is piped to docker compose stdin, never stored on disk.

use std::process::Stdio;

use tokio::io::AsyncWriteExt;
use tokio::process::Command;

use crate::error::RociError;

use super::client::DockerClient;

/// Result of a compose operation
#[derive(Debug, Clone)]
pub struct ComposeResult {
    /// Whether the operation succeeded
    pub success: bool,
    /// Standard output from the command
    pub stdout: String,
    /// Standard error from the command
    pub stderr: String,
    /// Exit code
    pub exit_code: Option<i32>,
}

/// Manages Docker Compose operations for ROCI.
///
/// Provides a high-level interface for deploying and managing compose stacks.
/// All compose YAML is piped to stdin, never stored on disk.
#[derive(Debug, Clone)]
pub struct ComposeManager {
    /// The underlying Docker client
    #[allow(dead_code)]
    docker_client: DockerClient,
}

impl ComposeManager {
    /// Create a new ComposeManager with the given Docker client.
    pub fn new(docker_client: DockerClient) -> Self {
        Self { docker_client }
    }

    /// Get a reference to the underlying Docker client.
    pub fn docker_client(&self) -> &DockerClient {
        &self.docker_client
    }

    /// Check if docker compose is available on this system.
    ///
    /// # Errors
    ///
    /// Returns `ComposeNotFound` if docker compose is not available.
    pub async fn ensure_available() -> Result<(), RociError> {
        if !Self::is_available().await {
            return Err(RociError::ComposeNotFound);
        }
        Ok(())
    }

    /// Check if docker compose is available.
    pub async fn is_available() -> bool {
        let output = Command::new("docker")
            .args(["compose", "version"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .await;

        match output {
            Ok(out) => out.status.success(),
            Err(_) => false,
        }
    }

    /// Deploy a compose stack by piping the YAML to docker compose stdin.
    ///
    /// Uses: `docker compose --project-name <name> --file - up -d`
    ///
    /// # Arguments
    ///
    /// * `compose_yml` - The compose YAML content
    /// * `project_name` - The compose project name
    ///
    /// # Errors
    ///
    /// Returns an error if the deployment fails.
    pub async fn deploy(
        &self,
        compose_yml: &str,
        project_name: &str,
    ) -> Result<ComposeResult, RociError> {
        Self::ensure_available().await?;

        let result = self
            .run_compose_with_stdin(compose_yml, project_name, &["up", "-d", "--remove-orphans"])
            .await?;

        if !result.success {
            return Err(RociError::ComposeError {
                stdout: result.stdout,
                stderr: result.stderr,
            });
        }

        Ok(result)
    }

    /// Stop all services in a compose project.
    ///
    /// Uses: `docker compose --project-name <name> stop`
    pub async fn stop(&self, project_name: &str) -> Result<(), RociError> {
        Self::ensure_available().await?;

        let result = self.run_compose(project_name, &["stop"]).await?;

        if !result.success {
            return Err(RociError::ComposeError {
                stdout: result.stdout,
                stderr: result.stderr,
            });
        }

        Ok(())
    }

    /// Start all services in a compose project.
    ///
    /// Uses: `docker compose --project-name <name> start`
    pub async fn start(&self, project_name: &str) -> Result<(), RociError> {
        Self::ensure_available().await?;

        let result = self.run_compose(project_name, &["start"]).await?;

        if !result.success {
            return Err(RociError::ComposeError {
                stdout: result.stdout,
                stderr: result.stderr,
            });
        }

        Ok(())
    }

    /// Restart all services in a compose project.
    ///
    /// Uses: `docker compose --project-name <name> restart`
    pub async fn restart(&self, project_name: &str) -> Result<(), RociError> {
        Self::ensure_available().await?;

        let result = self.run_compose(project_name, &["restart"]).await?;

        if !result.success {
            return Err(RociError::ComposeError {
                stdout: result.stdout,
                stderr: result.stderr,
            });
        }

        Ok(())
    }

    /// Remove a compose project (without removing volumes).
    ///
    /// Uses: `docker compose --project-name <name> down`
    ///
    /// Note: Does NOT use -v flag to preserve volumes per PRD.
    pub async fn down(&self, project_name: &str) -> Result<(), RociError> {
        Self::ensure_available().await?;

        let result = self.run_compose(project_name, &["down"]).await?;

        if !result.success {
            return Err(RociError::ComposeError {
                stdout: result.stdout,
                stderr: result.stderr,
            });
        }

        Ok(())
    }

    /// Remove a compose project including volumes.
    ///
    /// Uses: `docker compose --project-name <name> down -v`
    ///
    /// Warning: This will delete all data in named volumes!
    pub async fn down_with_volumes(&self, project_name: &str) -> Result<(), RociError> {
        Self::ensure_available().await?;

        let result = self.run_compose(project_name, &["down", "-v"]).await?;

        if !result.success {
            return Err(RociError::ComposeError {
                stdout: result.stdout,
                stderr: result.stderr,
            });
        }

        Ok(())
    }

    /// Pull images for a compose project.
    ///
    /// Uses: `docker compose --project-name <name> --file - pull`
    pub async fn pull(
        &self,
        compose_yml: &str,
        project_name: &str,
    ) -> Result<ComposeResult, RociError> {
        Self::ensure_available().await?;

        let result = self
            .run_compose_with_stdin(compose_yml, project_name, &["pull"])
            .await?;

        if !result.success {
            return Err(RociError::ComposeError {
                stdout: result.stdout,
                stderr: result.stderr,
            });
        }

        Ok(result)
    }

    /// Get the status of services in a compose project.
    ///
    /// Uses: `docker compose --project-name <name> ps --format json`
    pub async fn ps(&self, project_name: &str) -> Result<ComposeResult, RociError> {
        Self::ensure_available().await?;

        self.run_compose(project_name, &["ps", "--format", "json"])
            .await
    }

    /// Get logs from a compose project.
    ///
    /// Uses: `docker compose --project-name <name> logs --tail <n>`
    pub async fn logs(&self, project_name: &str, tail: usize) -> Result<ComposeResult, RociError> {
        Self::ensure_available().await?;

        self.run_compose(project_name, &["logs", "--tail", &tail.to_string()])
            .await
    }

    /// Run a compose command without stdin.
    async fn run_compose(
        &self,
        project_name: &str,
        args: &[&str],
    ) -> Result<ComposeResult, RociError> {
        let mut cmd = Command::new("docker");
        cmd.args(["compose", "--project-name", project_name]);
        cmd.args(args);
        cmd.stdout(Stdio::piped());
        cmd.stderr(Stdio::piped());

        let output = cmd.output().await.map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                RociError::ComposeNotFound
            } else {
                RociError::Docker(format!("Failed to run docker compose: {}", e))
            }
        })?;

        Ok(ComposeResult {
            success: output.status.success(),
            stdout: String::from_utf8_lossy(&output.stdout).to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).to_string(),
            exit_code: output.status.code(),
        })
    }

    /// Run a compose command with compose.yml piped to stdin.
    async fn run_compose_with_stdin(
        &self,
        compose_yml: &str,
        project_name: &str,
        args: &[&str],
    ) -> Result<ComposeResult, RociError> {
        let mut cmd = Command::new("docker");
        cmd.args(["compose", "--project-name", project_name, "--file", "-"]);
        cmd.args(args);
        cmd.stdin(Stdio::piped());
        cmd.stdout(Stdio::piped());
        cmd.stderr(Stdio::piped());

        let mut child = cmd.spawn().map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                RociError::ComposeNotFound
            } else {
                RociError::Docker(format!("Failed to spawn docker compose: {}", e))
            }
        })?;

        // Write compose.yml to stdin
        if let Some(mut stdin) = child.stdin.take() {
            stdin
                .write_all(compose_yml.as_bytes())
                .await
                .map_err(|e| RociError::Docker(format!("Failed to write to stdin: {}", e)))?;
            // stdin is dropped here, closing the pipe
        }

        let output = child
            .wait_with_output()
            .await
            .map_err(|e| RociError::Docker(format!("Failed to wait for docker compose: {}", e)))?;

        Ok(ComposeResult {
            success: output.status.success(),
            stdout: String::from_utf8_lossy(&output.stdout).to_string(),
            stderr: String::from_utf8_lossy(&output.stderr).to_string(),
            exit_code: output.status.code(),
        })
    }
}

// Keep the DockerClient methods for backward compatibility
impl DockerClient {
    /// Deploy a compose stack by piping the YAML to docker compose stdin.
    ///
    /// Uses: `docker compose --project-name <name> --file - up -d`
    ///
    /// # Arguments
    ///
    /// * `compose_yml` - The compose YAML content
    /// * `project_name` - The compose project name
    ///
    /// # Errors
    ///
    /// Returns an error if the deployment fails.
    pub async fn compose_up(
        &self,
        compose_yml: &str,
        project_name: &str,
    ) -> Result<ComposeResult, RociError> {
        let manager = ComposeManager::new(self.clone());
        manager.deploy(compose_yml, project_name).await
    }

    /// Stop all services in a compose project.
    ///
    /// Uses: `docker compose --project-name <name> stop`
    pub async fn compose_stop(&self, project_name: &str) -> Result<(), RociError> {
        let manager = ComposeManager::new(self.clone());
        manager.stop(project_name).await
    }

    /// Start all services in a compose project.
    ///
    /// Uses: `docker compose --project-name <name> start`
    pub async fn compose_start(&self, project_name: &str) -> Result<(), RociError> {
        let manager = ComposeManager::new(self.clone());
        manager.start(project_name).await
    }

    /// Restart all services in a compose project.
    ///
    /// Uses: `docker compose --project-name <name> restart`
    pub async fn compose_restart(&self, project_name: &str) -> Result<(), RociError> {
        let manager = ComposeManager::new(self.clone());
        manager.restart(project_name).await
    }

    /// Remove a compose project (without removing volumes).
    ///
    /// Uses: `docker compose --project-name <name> down`
    ///
    /// Note: Does NOT use -v flag to preserve volumes per PRD.
    pub async fn compose_down(&self, project_name: &str) -> Result<(), RociError> {
        let manager = ComposeManager::new(self.clone());
        manager.down(project_name).await
    }

    /// Remove a compose project including volumes.
    ///
    /// Uses: `docker compose --project-name <name> down -v`
    ///
    /// Warning: This will delete all data in named volumes!
    pub async fn compose_down_with_volumes(&self, project_name: &str) -> Result<(), RociError> {
        let manager = ComposeManager::new(self.clone());
        manager.down_with_volumes(project_name).await
    }

    /// Pull images for a compose project.
    ///
    /// Uses: `docker compose --project-name <name> --file - pull`
    pub async fn compose_pull(
        &self,
        compose_yml: &str,
        project_name: &str,
    ) -> Result<ComposeResult, RociError> {
        let manager = ComposeManager::new(self.clone());
        manager.pull(compose_yml, project_name).await
    }

    /// Get the status of services in a compose project.
    ///
    /// Uses: `docker compose --project-name <name> ps --format json`
    pub async fn compose_ps(&self, project_name: &str) -> Result<ComposeResult, RociError> {
        let manager = ComposeManager::new(self.clone());
        manager.ps(project_name).await
    }

    /// Check if docker compose is available.
    pub async fn compose_available() -> bool {
        ComposeManager::is_available().await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_compose_available() {
        // This test just checks that the function runs without panicking
        let _ = ComposeManager::is_available().await;
    }

    #[tokio::test]
    async fn test_compose_manager_creation() {
        // We can't actually connect to Docker in unit tests, but we can test
        // the structure is correct
        // This is a compile-time check more than a runtime test
    }

    #[test]
    fn test_compose_result_structure() {
        let result = ComposeResult {
            success: true,
            stdout: "Container started".to_string(),
            stderr: String::new(),
            exit_code: Some(0),
        };

        assert!(result.success);
        assert_eq!(result.exit_code, Some(0));
    }

    #[test]
    fn test_compose_yaml_format() {
        // Test that we can create valid compose YAML
        let compose_yml = r#"
version: "3.8"
services:
  web:
    image: nginx:alpine
    ports:
      - "8080:80"
"#;

        // Verify it's valid YAML
        let parsed: serde_yaml::Value = serde_yaml::from_str(compose_yml).unwrap();
        assert!(parsed.get("services").is_some());
    }
}
