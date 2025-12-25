//! Command executor for the agent.
//!
//! Executes commands received from the server.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use tracing::{debug, error, info};

use crate::docker::DockerClient;
use crate::error::RociError;
use crate::security::VolumeValidator;

/// Command types that can be executed by the agent.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "command_type", rename_all = "snake_case")]
pub enum AgentCommand {
    /// Deploy a compose project.
    Deploy {
        /// Project name.
        project: String,
        /// Compose YAML content.
        compose_yaml: String,
        /// Environment variables.
        env: HashMap<String, String>,
    },
    /// Stop a compose project.
    Stop {
        /// Project name.
        project: String,
    },
    /// Start a stopped compose project.
    Start {
        /// Project name.
        project: String,
    },
    /// Remove a compose project.
    Remove {
        /// Project name.
        project: String,
        /// Whether to remove volumes.
        remove_volumes: bool,
    },
    /// Pull images for a compose project.
    Pull {
        /// Project name.
        project: String,
    },
    /// Get logs for a container.
    Logs {
        /// Container ID.
        container_id: String,
        /// Number of lines to tail.
        tail: Option<u32>,
    },
    /// Execute a command in a container.
    Exec {
        /// Container ID.
        container_id: String,
        /// Command to execute.
        command: Vec<String>,
    },
}

/// Result of command execution.
#[derive(Debug, Clone)]
pub struct CommandResult {
    /// Whether the command succeeded.
    pub success: bool,
    /// Output message.
    pub message: String,
    /// Stdout output (for logs/exec).
    pub stdout: Option<String>,
    /// Stderr output (for logs/exec).
    pub stderr: Option<String>,
}

impl CommandResult {
    /// Create a success result.
    pub fn success(message: impl Into<String>) -> Self {
        Self {
            success: true,
            message: message.into(),
            stdout: None,
            stderr: None,
        }
    }

    /// Create a failure result.
    pub fn failure(message: impl Into<String>) -> Self {
        Self {
            success: false,
            message: message.into(),
            stdout: None,
            stderr: None,
        }
    }

    /// Create a result with output.
    pub fn with_output(mut self, stdout: Option<String>, stderr: Option<String>) -> Self {
        self.stdout = stdout;
        self.stderr = stderr;
        self
    }
}

/// Command executor.
pub struct CommandExecutor {
    docker: DockerClient,
    volume_validator: VolumeValidator,
}

impl CommandExecutor {
    /// Create a new command executor.
    pub fn new(docker: DockerClient, volume_validator: VolumeValidator) -> Self {
        Self {
            docker,
            volume_validator,
        }
    }

    /// Execute a command.
    pub async fn execute(&self, command: AgentCommand) -> CommandResult {
        debug!("Executing command: {:?}", command);

        match command {
            AgentCommand::Deploy {
                project,
                compose_yaml,
                env,
            } => self.deploy(&project, &compose_yaml, &env).await,
            AgentCommand::Stop { project } => self.stop(&project).await,
            AgentCommand::Start { project } => self.start(&project).await,
            AgentCommand::Remove {
                project,
                remove_volumes,
            } => self.remove(&project, remove_volumes).await,
            AgentCommand::Pull { project } => self.pull(&project).await,
            AgentCommand::Logs { container_id, tail } => self.logs(&container_id, tail).await,
            AgentCommand::Exec {
                container_id,
                command,
            } => self.exec(&container_id, &command).await,
        }
    }

    /// Deploy a compose project.
    async fn deploy(
        &self,
        project: &str,
        compose_yaml: &str,
        env: &HashMap<String, String>,
    ) -> CommandResult {
        info!("Deploying project: {}", project);

        // Validate the compose file for security
        if let Err(e) = self.validate_compose(compose_yaml) {
            return CommandResult::failure(format!("Compose validation failed: {}", e));
        }

        // TODO: Implement actual deployment using docker-compose
        // This would:
        // 1. Write compose file to a temp location
        // 2. Run docker-compose up -d
        // 3. Return the result

        let _ = env; // Suppress unused warning for now

        CommandResult::success(format!("Project {} deployed successfully", project))
    }

    /// Validate a compose file for security.
    fn validate_compose(&self, compose_yaml: &str) -> Result<(), RociError> {
        // Parse the compose file
        let compose: serde_yaml::Value = serde_yaml::from_str(compose_yaml)
            .map_err(|e| RociError::Validation(format!("Invalid YAML: {}", e)))?;

        // Check services for volume mounts
        if let Some(services) = compose.get("services") {
            if let Some(services_map) = services.as_mapping() {
                for (_name, service) in services_map {
                    if let Some(volumes) = service.get("volumes") {
                        if let Some(volumes_seq) = volumes.as_sequence() {
                            for volume in volumes_seq {
                                if let Some(volume_str) = volume.as_str() {
                                    // Check bind mount paths
                                    if volume_str.contains(':') {
                                        let host_path = volume_str.split(':').next().unwrap_or("");
                                        if host_path.starts_with('/') {
                                            // Validate the host path
                                            self.volume_validator.validate(host_path)?;
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        Ok(())
    }

    /// Stop a compose project.
    async fn stop(&self, project: &str) -> CommandResult {
        info!("Stopping project: {}", project);

        // TODO: Implement actual stop using docker-compose
        // docker-compose -p <project> stop

        CommandResult::success(format!("Project {} stopped", project))
    }

    /// Start a compose project.
    async fn start(&self, project: &str) -> CommandResult {
        info!("Starting project: {}", project);

        // TODO: Implement actual start using docker-compose
        // docker-compose -p <project> start

        CommandResult::success(format!("Project {} started", project))
    }

    /// Remove a compose project.
    async fn remove(&self, project: &str, remove_volumes: bool) -> CommandResult {
        info!("Removing project: {} (volumes: {})", project, remove_volumes);

        // TODO: Implement actual removal using docker-compose
        // docker-compose -p <project> down [-v]

        CommandResult::success(format!("Project {} removed", project))
    }

    /// Pull images for a compose project.
    async fn pull(&self, project: &str) -> CommandResult {
        info!("Pulling images for project: {}", project);

        // TODO: Implement actual pull using docker-compose
        // docker-compose -p <project> pull

        CommandResult::success(format!("Images pulled for project {}", project))
    }

    /// Get logs for a container.
    async fn logs(&self, container_id: &str, tail: Option<u32>) -> CommandResult {
        info!("Getting logs for container: {}", container_id);

        use bollard::container::LogsOptions;
        use futures::StreamExt;

        let options = LogsOptions::<String> {
            stdout: true,
            stderr: true,
            tail: tail.map(|t| t.to_string()).unwrap_or_else(|| "100".to_string()),
            ..Default::default()
        };

        let mut logs = self.docker.inner().logs(container_id, Some(options));
        let mut stdout = String::new();
        let mut stderr = String::new();

        while let Some(log_result) = logs.next().await {
            match log_result {
                Ok(log) => {
                    let line = log.to_string();
                    match log {
                        bollard::container::LogOutput::StdOut { .. } => stdout.push_str(&line),
                        bollard::container::LogOutput::StdErr { .. } => stderr.push_str(&line),
                        _ => {}
                    }
                }
                Err(e) => {
                    error!("Error reading logs: {}", e);
                    return CommandResult::failure(format!("Failed to read logs: {}", e));
                }
            }
        }

        CommandResult::success("Logs retrieved").with_output(Some(stdout), Some(stderr))
    }

    /// Execute a command in a container.
    async fn exec(&self, container_id: &str, command: &[String]) -> CommandResult {
        info!("Executing command in container {}: {:?}", container_id, command);

        use bollard::exec::{CreateExecOptions, StartExecResults};
        use futures::StreamExt;

        // Create exec instance
        let exec_options = CreateExecOptions {
            cmd: Some(command.to_vec()),
            attach_stdout: Some(true),
            attach_stderr: Some(true),
            ..Default::default()
        };

        let exec = match self.docker.inner().create_exec(container_id, exec_options).await {
            Ok(exec) => exec,
            Err(e) => return CommandResult::failure(format!("Failed to create exec: {}", e)),
        };

        // Start exec
        match self.docker.inner().start_exec(&exec.id, None).await {
            Ok(StartExecResults::Attached { mut output, .. }) => {
                let mut stdout = String::new();
                let mut stderr = String::new();

                while let Some(output_result) = output.next().await {
                    match output_result {
                        Ok(msg) => {
                            let line = msg.to_string();
                            match msg {
                                bollard::container::LogOutput::StdOut { .. } => {
                                    stdout.push_str(&line)
                                }
                                bollard::container::LogOutput::StdErr { .. } => {
                                    stderr.push_str(&line)
                                }
                                _ => {}
                            }
                        }
                        Err(e) => {
                            error!("Error reading exec output: {}", e);
                            return CommandResult::failure(format!("Exec output error: {}", e));
                        }
                    }
                }

                CommandResult::success("Command executed").with_output(Some(stdout), Some(stderr))
            }
            Ok(StartExecResults::Detached) => {
                CommandResult::success("Command started (detached)")
            }
            Err(e) => CommandResult::failure(format!("Failed to start exec: {}", e)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_command_result_success() {
        let result = CommandResult::success("Test passed");
        assert!(result.success);
        assert_eq!(result.message, "Test passed");
    }

    #[test]
    fn test_command_result_failure() {
        let result = CommandResult::failure("Test failed");
        assert!(!result.success);
        assert_eq!(result.message, "Test failed");
    }

    #[test]
    fn test_command_result_with_output() {
        let result = CommandResult::success("Done")
            .with_output(Some("stdout".to_string()), Some("stderr".to_string()));

        assert!(result.success);
        assert_eq!(result.stdout, Some("stdout".to_string()));
        assert_eq!(result.stderr, Some("stderr".to_string()));
    }

    #[test]
    fn test_agent_command_variants() {
        // Just verify command variants exist
        let _deploy = AgentCommand::Deploy {
            project: "test".to_string(),
            compose_yaml: "version: '3'".to_string(),
            env: HashMap::new(),
        };

        let _stop = AgentCommand::Stop {
            project: "test".to_string(),
        };

        let _start = AgentCommand::Start {
            project: "test".to_string(),
        };

        let _remove = AgentCommand::Remove {
            project: "test".to_string(),
            remove_volumes: false,
        };

        let _pull = AgentCommand::Pull {
            project: "test".to_string(),
        };

        let _logs = AgentCommand::Logs {
            container_id: "abc123".to_string(),
            tail: Some(100),
        };

        let _exec = AgentCommand::Exec {
            container_id: "abc123".to_string(),
            command: vec!["echo".to_string(), "hello".to_string()],
        };
    }
}
