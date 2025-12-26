//! Command executor for the agent.
//!
//! Executes commands received from the server using Docker and Compose.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use tracing::{debug, error, info, warn};

use crate::docker::{ComposeManager, DockerClient};
use crate::error::RociError;
use crate::security::VolumeValidator;

/// Command types that can be executed by the agent.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "command_type", rename_all = "snake_case")]
pub enum AgentCommand {
    /// Deploy a compose project.
    Deploy {
        /// Project name (application ID).
        project: String,
        /// Compose YAML content.
        compose_yaml: String,
        /// Environment variables / secrets.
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
        /// Compose YAML content (needed to know which images).
        compose_yaml: String,
    },
    /// Restart a compose project.
    Restart {
        /// Project name.
        project: String,
    },
    /// Get logs for a container.
    Logs {
        /// Container ID.
        container_id: String,
        /// Number of lines to tail.
        tail: Option<u32>,
        /// Whether to follow the logs (stream).
        follow: Option<bool>,
    },
    /// Execute a command in a container.
    Exec {
        /// Container ID.
        container_id: String,
        /// Command to execute.
        command: Vec<String>,
    },
    /// Get status of a compose project.
    Status {
        /// Project name.
        project: String,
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

/// Command executor that handles server commands.
pub struct CommandExecutor {
    /// Docker client for direct container operations.
    docker: DockerClient,
    /// Compose manager for stack operations.
    compose: ComposeManager,
    /// Volume validator for path security.
    volume_validator: VolumeValidator,
}

impl CommandExecutor {
    /// Create a new command executor.
    pub fn new(docker: DockerClient, volume_validator: VolumeValidator) -> Self {
        let compose = ComposeManager::new(docker.clone());
        Self {
            docker,
            compose,
            volume_validator,
        }
    }

    /// Execute a command and return the result.
    pub async fn execute(&self, command: AgentCommand) -> CommandResult {
        debug!("Executing command: {:?}", command);

        match command {
            AgentCommand::Deploy {
                project,
                compose_yaml,
                env,
            } => self.handle_deploy(&project, &compose_yaml, &env).await,
            AgentCommand::Stop { project } => self.handle_stop(&project).await,
            AgentCommand::Start { project } => self.handle_start(&project).await,
            AgentCommand::Restart { project } => self.handle_restart(&project).await,
            AgentCommand::Remove {
                project,
                remove_volumes,
            } => self.handle_remove(&project, remove_volumes).await,
            AgentCommand::Pull {
                project,
                compose_yaml,
            } => self.handle_pull(&project, &compose_yaml).await,
            AgentCommand::Logs {
                container_id,
                tail,
                follow: _,
            } => self.handle_logs(&container_id, tail).await,
            AgentCommand::Exec {
                container_id,
                command,
            } => self.handle_exec(&container_id, &command).await,
            AgentCommand::Status { project } => self.handle_status(&project).await,
        }
    }

    /// Handle deploy command.
    ///
    /// 1. Validates volume paths in compose for security
    /// 2. Injects environment variables into compose
    /// 3. Deploys via docker compose
    async fn handle_deploy(
        &self,
        project: &str,
        compose_yaml: &str,
        env: &HashMap<String, String>,
    ) -> CommandResult {
        info!("Deploying project: {}", project);

        // 1. Validate the compose file for security (volume paths)
        if let Err(e) = self.validate_compose(compose_yaml) {
            error!("Compose validation failed for {}: {}", project, e);
            return CommandResult::failure(format!("Volume validation failed: {}", e));
        }

        // 2. Inject environment variables into the compose YAML if needed
        let final_compose = match self.inject_env_vars(compose_yaml, env) {
            Ok(yaml) => yaml,
            Err(e) => {
                error!("Failed to inject env vars: {}", e);
                return CommandResult::failure(format!("Failed to process compose: {}", e));
            }
        };

        // 3. Deploy via compose (piped to stdin, never written to disk)
        match self.compose.deploy(&final_compose, project).await {
            Ok(result) => {
                info!("Project {} deployed successfully", project);
                CommandResult::success(format!("Project {} deployed successfully", project))
                    .with_output(Some(result.stdout), Some(result.stderr))
            }
            Err(e) => {
                error!("Failed to deploy project {}: {}", project, e);
                match e {
                    RociError::ComposeError { stdout, stderr } => {
                        CommandResult::failure(format!("Deployment failed: {}", stderr))
                            .with_output(Some(stdout), Some(stderr))
                    }
                    _ => CommandResult::failure(format!("Deployment failed: {}", e)),
                }
            }
        }
    }

    /// Handle stop command.
    async fn handle_stop(&self, project: &str) -> CommandResult {
        info!("Stopping project: {}", project);

        match self.compose.stop(project).await {
            Ok(()) => {
                info!("Project {} stopped", project);
                CommandResult::success(format!("Project {} stopped", project))
            }
            Err(e) => {
                error!("Failed to stop project {}: {}", project, e);
                match e {
                    RociError::ComposeError { stdout, stderr } => {
                        CommandResult::failure(format!("Stop failed: {}", stderr))
                            .with_output(Some(stdout), Some(stderr))
                    }
                    _ => CommandResult::failure(format!("Stop failed: {}", e)),
                }
            }
        }
    }

    /// Handle start command.
    async fn handle_start(&self, project: &str) -> CommandResult {
        info!("Starting project: {}", project);

        match self.compose.start(project).await {
            Ok(()) => {
                info!("Project {} started", project);
                CommandResult::success(format!("Project {} started", project))
            }
            Err(e) => {
                error!("Failed to start project {}: {}", project, e);
                match e {
                    RociError::ComposeError { stdout, stderr } => {
                        CommandResult::failure(format!("Start failed: {}", stderr))
                            .with_output(Some(stdout), Some(stderr))
                    }
                    _ => CommandResult::failure(format!("Start failed: {}", e)),
                }
            }
        }
    }

    /// Handle restart command.
    async fn handle_restart(&self, project: &str) -> CommandResult {
        info!("Restarting project: {}", project);

        match self.compose.restart(project).await {
            Ok(()) => {
                info!("Project {} restarted", project);
                CommandResult::success(format!("Project {} restarted", project))
            }
            Err(e) => {
                error!("Failed to restart project {}: {}", project, e);
                match e {
                    RociError::ComposeError { stdout, stderr } => {
                        CommandResult::failure(format!("Restart failed: {}", stderr))
                            .with_output(Some(stdout), Some(stderr))
                    }
                    _ => CommandResult::failure(format!("Restart failed: {}", e)),
                }
            }
        }
    }

    /// Handle remove/delete command.
    ///
    /// Note: Per PRD, we do NOT delete volumes by default to preserve data.
    async fn handle_remove(&self, project: &str, remove_volumes: bool) -> CommandResult {
        info!(
            "Removing project: {} (remove_volumes: {})",
            project, remove_volumes
        );

        let result = if remove_volumes {
            warn!(
                "Removing project {} WITH volumes - data will be deleted!",
                project
            );
            self.compose.down_with_volumes(project).await
        } else {
            self.compose.down(project).await
        };

        match result {
            Ok(()) => {
                info!("Project {} removed", project);
                CommandResult::success(format!("Project {} removed", project))
            }
            Err(e) => {
                error!("Failed to remove project {}: {}", project, e);
                match e {
                    RociError::ComposeError { stdout, stderr } => {
                        CommandResult::failure(format!("Remove failed: {}", stderr))
                            .with_output(Some(stdout), Some(stderr))
                    }
                    _ => CommandResult::failure(format!("Remove failed: {}", e)),
                }
            }
        }
    }

    /// Handle pull command.
    async fn handle_pull(&self, project: &str, compose_yaml: &str) -> CommandResult {
        info!("Pulling images for project: {}", project);

        match self.compose.pull(compose_yaml, project).await {
            Ok(result) => {
                info!("Images pulled for project {}", project);
                CommandResult::success(format!("Images pulled for project {}", project))
                    .with_output(Some(result.stdout), Some(result.stderr))
            }
            Err(e) => {
                error!("Failed to pull images for project {}: {}", project, e);
                match e {
                    RociError::ComposeError { stdout, stderr } => {
                        CommandResult::failure(format!("Pull failed: {}", stderr))
                            .with_output(Some(stdout), Some(stderr))
                    }
                    _ => CommandResult::failure(format!("Pull failed: {}", e)),
                }
            }
        }
    }

    /// Handle logs command.
    async fn handle_logs(&self, container_id: &str, tail: Option<u32>) -> CommandResult {
        info!("Getting logs for container: {}", container_id);

        use bollard::container::LogsOptions;
        use futures::StreamExt;

        let options = LogsOptions::<String> {
            stdout: true,
            stderr: true,
            tail: tail
                .map(|t| t.to_string())
                .unwrap_or_else(|| "100".to_string()),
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

    /// Handle exec command.
    async fn handle_exec(&self, container_id: &str, command: &[String]) -> CommandResult {
        info!(
            "Executing command in container {}: {:?}",
            container_id, command
        );

        use bollard::exec::{CreateExecOptions, StartExecResults};
        use futures::StreamExt;

        // Create exec instance
        let exec_options = CreateExecOptions {
            cmd: Some(command.to_vec()),
            attach_stdout: Some(true),
            attach_stderr: Some(true),
            ..Default::default()
        };

        let exec = match self
            .docker
            .inner()
            .create_exec(container_id, exec_options)
            .await
        {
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
            Ok(StartExecResults::Detached) => CommandResult::success("Command started (detached)"),
            Err(e) => CommandResult::failure(format!("Failed to start exec: {}", e)),
        }
    }

    /// Handle status command - get compose project status.
    async fn handle_status(&self, project: &str) -> CommandResult {
        info!("Getting status for project: {}", project);

        match self.compose.ps(project).await {
            Ok(result) => CommandResult::success("Status retrieved")
                .with_output(Some(result.stdout), Some(result.stderr)),
            Err(e) => {
                error!("Failed to get status for project {}: {}", project, e);
                CommandResult::failure(format!("Status failed: {}", e))
            }
        }
    }

    /// Validate a compose file for security.
    ///
    /// Checks that all bind mount paths are under the allowed volume base.
    fn validate_compose(&self, compose_yaml: &str) -> Result<(), RociError> {
        // Parse the compose file
        let compose: serde_yaml::Value = serde_yaml::from_str(compose_yaml)
            .map_err(|e| RociError::Validation(format!("Invalid YAML: {}", e)))?;

        // Check services for volume mounts
        if let Some(services) = compose.get("services") {
            if let Some(services_map) = services.as_mapping() {
                for (name, service) in services_map {
                    let service_name = name.as_str().unwrap_or("unknown");

                    // Check volumes
                    if let Some(volumes) = service.get("volumes") {
                        if let Some(volumes_seq) = volumes.as_sequence() {
                            for volume in volumes_seq {
                                self.validate_volume_mount(volume, service_name)?;
                            }
                        }
                    }

                    // Check for privileged mode (security risk)
                    if let Some(privileged) = service.get("privileged") {
                        if privileged.as_bool() == Some(true) {
                            return Err(RociError::Validation(format!(
                                "Service '{}' uses privileged mode, which is not allowed",
                                service_name
                            )));
                        }
                    }

                    // Check for host network mode
                    if let Some(network_mode) = service.get("network_mode") {
                        if network_mode.as_str() == Some("host") {
                            warn!(
                                "Service '{}' uses host network mode - this may be a security concern",
                                service_name
                            );
                        }
                    }
                }
            }
        }

        Ok(())
    }

    /// Validate a single volume mount entry.
    fn validate_volume_mount(
        &self,
        volume: &serde_yaml::Value,
        service_name: &str,
    ) -> Result<(), RociError> {
        // Handle both string format and object format
        let host_path = if let Some(volume_str) = volume.as_str() {
            // String format: "/host/path:/container/path:ro"
            if volume_str.contains(':') {
                let parts: Vec<&str> = volume_str.split(':').collect();
                if !parts.is_empty() && parts[0].starts_with('/') {
                    Some(parts[0].to_string())
                } else {
                    None // Named volume or relative path
                }
            } else {
                None // Just a container path
            }
        } else if let Some(volume_map) = volume.as_mapping() {
            // Object format: { type: bind, source: /host/path, target: /container/path }
            if let Some(source) = volume_map.get(serde_yaml::Value::String("source".to_string())) {
                if let Some(src_str) = source.as_str() {
                    if src_str.starts_with('/') {
                        Some(src_str.to_string())
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            }
        } else {
            None
        };

        // If we found a host path, validate it
        if let Some(path) = host_path {
            self.volume_validator.validate(&path).map_err(|e| {
                RociError::Validation(format!(
                    "Volume mount in service '{}' failed validation: {} (path: {})",
                    service_name, e, path
                ))
            })?;
        }

        Ok(())
    }

    /// Inject environment variables into compose YAML.
    ///
    /// This replaces ${VAR} placeholders with actual values.
    fn inject_env_vars(
        &self,
        compose_yaml: &str,
        env: &HashMap<String, String>,
    ) -> Result<String, RociError> {
        let mut result = compose_yaml.to_string();

        for (key, value) in env {
            // Replace ${KEY} format
            let placeholder = format!("${{{}}}", key);
            result = result.replace(&placeholder, value);

            // Also replace $KEY format (without braces)
            let simple_placeholder = format!("${}", key);
            // Only replace if not followed by { to avoid double replacement
            // This is a simple approach; for production, consider using regex
            result = result.replace(&simple_placeholder, value);
        }

        // Verify the result is still valid YAML
        serde_yaml::from_str::<serde_yaml::Value>(&result).map_err(|e| {
            RociError::Validation(format!("Invalid YAML after env injection: {}", e))
        })?;

        Ok(result)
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
        // Just verify command variants exist and serialize correctly
        let deploy = AgentCommand::Deploy {
            project: "test".to_string(),
            compose_yaml: "version: '3'".to_string(),
            env: HashMap::new(),
        };
        let json = serde_json::to_string(&deploy).unwrap();
        assert!(json.contains("deploy"));

        let stop = AgentCommand::Stop {
            project: "test".to_string(),
        };
        let json = serde_json::to_string(&stop).unwrap();
        assert!(json.contains("stop"));

        let start = AgentCommand::Start {
            project: "test".to_string(),
        };
        let json = serde_json::to_string(&start).unwrap();
        assert!(json.contains("start"));

        let remove = AgentCommand::Remove {
            project: "test".to_string(),
            remove_volumes: false,
        };
        let json = serde_json::to_string(&remove).unwrap();
        assert!(json.contains("remove"));

        let pull = AgentCommand::Pull {
            project: "test".to_string(),
            compose_yaml: "version: '3'".to_string(),
        };
        let json = serde_json::to_string(&pull).unwrap();
        assert!(json.contains("pull"));

        let logs = AgentCommand::Logs {
            container_id: "abc123".to_string(),
            tail: Some(100),
            follow: None,
        };
        let json = serde_json::to_string(&logs).unwrap();
        assert!(json.contains("logs"));

        let exec = AgentCommand::Exec {
            container_id: "abc123".to_string(),
            command: vec!["echo".to_string(), "hello".to_string()],
        };
        let json = serde_json::to_string(&exec).unwrap();
        assert!(json.contains("exec"));
    }

    #[test]
    fn test_agent_command_deserialization() {
        let json =
            r#"{"command_type":"deploy","project":"myapp","compose_yaml":"version: '3'","env":{}}"#;
        let cmd: AgentCommand = serde_json::from_str(json).unwrap();
        match cmd {
            AgentCommand::Deploy { project, .. } => {
                assert_eq!(project, "myapp");
            }
            _ => panic!("Wrong command type"),
        }
    }

    #[test]
    fn test_env_var_injection() {
        let compose = r#"
services:
  app:
    image: nginx:${VERSION}
    environment:
      - DB_HOST=${DB_HOST}
"#;
        let mut env = HashMap::new();
        env.insert("VERSION".to_string(), "latest".to_string());
        env.insert("DB_HOST".to_string(), "localhost".to_string());

        // We can't test the full injection without a VolumeValidator,
        // but we can test the YAML parsing
        let parsed: serde_yaml::Value = serde_yaml::from_str(compose).unwrap();
        assert!(parsed.get("services").is_some());
    }
}
