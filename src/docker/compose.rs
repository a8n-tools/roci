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
        self.run_compose_with_stdin(
            compose_yml,
            project_name,
            &["up", "-d", "--remove-orphans"],
        )
        .await
    }

    /// Stop all services in a compose project.
    ///
    /// Uses: `docker compose --project-name <name> stop`
    pub async fn compose_stop(&self, project_name: &str) -> Result<ComposeResult, RociError> {
        self.run_compose(project_name, &["stop"]).await
    }

    /// Start all services in a compose project.
    ///
    /// Uses: `docker compose --project-name <name> start`
    pub async fn compose_start(&self, project_name: &str) -> Result<ComposeResult, RociError> {
        self.run_compose(project_name, &["start"]).await
    }

    /// Restart all services in a compose project.
    ///
    /// Uses: `docker compose --project-name <name> restart`
    pub async fn compose_restart(&self, project_name: &str) -> Result<ComposeResult, RociError> {
        self.run_compose(project_name, &["restart"]).await
    }

    /// Remove a compose project (without removing volumes).
    ///
    /// Uses: `docker compose --project-name <name> down`
    ///
    /// Note: Does NOT use -v flag to preserve volumes per PRD.
    pub async fn compose_down(&self, project_name: &str) -> Result<ComposeResult, RociError> {
        self.run_compose(project_name, &["down"]).await
    }

    /// Remove a compose project including volumes.
    ///
    /// Uses: `docker compose --project-name <name> down -v`
    ///
    /// Warning: This will delete all data in named volumes!
    pub async fn compose_down_with_volumes(
        &self,
        project_name: &str,
    ) -> Result<ComposeResult, RociError> {
        self.run_compose(project_name, &["down", "-v"]).await
    }

    /// Pull images for a compose project.
    ///
    /// Uses: `docker compose --project-name <name> --file - pull`
    pub async fn compose_pull(
        &self,
        compose_yml: &str,
        project_name: &str,
    ) -> Result<ComposeResult, RociError> {
        self.run_compose_with_stdin(compose_yml, project_name, &["pull"])
            .await
    }

    /// Get the status of services in a compose project.
    ///
    /// Uses: `docker compose --project-name <name> ps --format json`
    pub async fn compose_ps(&self, project_name: &str) -> Result<ComposeResult, RociError> {
        self.run_compose(project_name, &["ps", "--format", "json"])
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

        let output = cmd
            .output()
            .await
            .map_err(|e| RociError::Docker(format!("Failed to run docker compose: {}", e)))?;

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

        let mut child = cmd
            .spawn()
            .map_err(|e| RociError::Docker(format!("Failed to spawn docker compose: {}", e)))?;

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

    /// Check if docker compose is available.
    pub async fn compose_available() -> bool {
        let output = Command::new("docker")
            .args(["compose", "version"])
            .output()
            .await;

        match output {
            Ok(out) => out.status.success(),
            Err(_) => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_compose_available() {
        // This test just checks that the function runs without panicking
        let _ = DockerClient::compose_available().await;
    }
}
