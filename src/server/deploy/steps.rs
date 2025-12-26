//! Deployment steps and status tracking.
//!
//! This module defines the deployment pipeline steps and provides
//! status tracking for the deployment orchestration process.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::types::AgentId;

/// Status of a deployment operation.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum DeploymentStatus {
    /// Deployment is pending (not yet started).
    Pending,
    /// Fetching image templates from the repository.
    FetchingTemplates,
    /// Fetching secrets and variables from Infisical.
    FetchingSecrets,
    /// Rendering compose.yml via Nickel.
    Rendering,
    /// Validating the rendered compose.yml.
    Validating,
    /// Sending deployment to agent.
    Deploying,
    /// Deployment completed successfully.
    Completed,
    /// Deployment failed at a specific step.
    Failed {
        /// Which step failed.
        step: String,
        /// Error message describing the failure.
        error: String,
    },
}

impl DeploymentStatus {
    /// Create a failed status from the current step and an error.
    pub fn failed(step: impl Into<String>, error: impl Into<String>) -> Self {
        Self::Failed {
            step: step.into(),
            error: error.into(),
        }
    }

    /// Check if the deployment is in a terminal state (completed or failed).
    pub fn is_terminal(&self) -> bool {
        matches!(self, Self::Completed | Self::Failed { .. })
    }

    /// Check if the deployment is still in progress.
    pub fn is_in_progress(&self) -> bool {
        !self.is_terminal() && !matches!(self, Self::Pending)
    }

    /// Get the step name for the current status.
    pub fn step_name(&self) -> &str {
        match self {
            Self::Pending => "pending",
            Self::FetchingTemplates => "fetch_templates",
            Self::FetchingSecrets => "fetch_secrets",
            Self::Rendering => "render",
            Self::Validating => "validate",
            Self::Deploying => "deploy",
            Self::Completed => "completed",
            Self::Failed { step, .. } => step,
        }
    }
}

impl std::fmt::Display for DeploymentStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Pending => write!(f, "Pending"),
            Self::FetchingTemplates => write!(f, "Fetching templates"),
            Self::FetchingSecrets => write!(f, "Fetching secrets"),
            Self::Rendering => write!(f, "Rendering compose"),
            Self::Validating => write!(f, "Validating compose"),
            Self::Deploying => write!(f, "Deploying to agent"),
            Self::Completed => write!(f, "Completed"),
            Self::Failed { step, error } => write!(f, "Failed at {}: {}", step, error),
        }
    }
}

/// Reference to an image template.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageRef {
    /// Template name (e.g., "nginx", "postgres").
    pub name: String,
    /// Template version (e.g., "1.0", "latest").
    pub version: String,
}

impl ImageRef {
    /// Create a new image reference.
    pub fn new(name: impl Into<String>, version: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            version: version.into(),
        }
    }
}

/// Request to deploy an application.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeployRequest {
    /// Application URI (unique identifier).
    pub uri: String,
    /// Human-readable name.
    pub name: String,
    /// Image templates to use for this deployment.
    pub images: Vec<ImageRef>,
    /// Target agent ID.
    pub agent_id: AgentId,
    /// Configuration variables (non-secret).
    pub variables: HashMap<String, String>,
    /// Secret references (keys for secrets stored in Infisical).
    pub secret_refs: Vec<String>,
    /// Infisical project ID for this application.
    pub project_id: String,
    /// Infisical environment slug.
    pub environment: String,
}

impl DeployRequest {
    /// Create a new deploy request.
    pub fn new(
        uri: impl Into<String>,
        name: impl Into<String>,
        agent_id: AgentId,
        project_id: impl Into<String>,
        environment: impl Into<String>,
    ) -> Self {
        Self {
            uri: uri.into(),
            name: name.into(),
            images: Vec::new(),
            agent_id,
            variables: HashMap::new(),
            secret_refs: Vec::new(),
            project_id: project_id.into(),
            environment: environment.into(),
        }
    }

    /// Add an image template to this request.
    pub fn with_image(mut self, name: impl Into<String>, version: impl Into<String>) -> Self {
        self.images.push(ImageRef::new(name, version));
        self
    }

    /// Add a configuration variable.
    pub fn with_variable(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.variables.insert(key.into(), value.into());
        self
    }

    /// Add a secret reference.
    pub fn with_secret_ref(mut self, key: impl Into<String>) -> Self {
        self.secret_refs.push(key.into());
        self
    }
}

/// Result of a successful deployment.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeployResult {
    /// Whether the deployment was successful.
    pub success: bool,
    /// The rendered compose.yml content.
    pub compose_yml: String,
    /// Message from the deployment.
    pub message: Option<String>,
}

impl DeployResult {
    /// Create a successful deployment result.
    pub fn success(compose_yml: impl Into<String>) -> Self {
        Self {
            success: true,
            compose_yml: compose_yml.into(),
            message: None,
        }
    }

    /// Add a message to the result.
    pub fn with_message(mut self, message: impl Into<String>) -> Self {
        self.message = Some(message.into());
        self
    }
}

/// Tracks the progress of a deployment operation.
#[derive(Debug, Clone)]
pub struct DeploymentProgress {
    /// Current status.
    pub status: DeploymentStatus,
    /// Timestamps for each step.
    pub step_times: HashMap<String, std::time::Instant>,
    /// When the deployment started.
    pub started_at: std::time::Instant,
}

impl DeploymentProgress {
    /// Create a new deployment progress tracker.
    pub fn new() -> Self {
        Self {
            status: DeploymentStatus::Pending,
            step_times: HashMap::new(),
            started_at: std::time::Instant::now(),
        }
    }

    /// Update the status and record the step time.
    pub fn update_status(&mut self, status: DeploymentStatus) {
        let step_name = status.step_name().to_string();
        self.step_times.insert(step_name, std::time::Instant::now());
        self.status = status;
    }

    /// Get the elapsed time since the deployment started.
    pub fn elapsed(&self) -> std::time::Duration {
        self.started_at.elapsed()
    }

    /// Get the duration of a specific step (if it has started).
    pub fn step_duration(
        &self,
        step: &str,
        next_step: Option<&str>,
    ) -> Option<std::time::Duration> {
        let start = self.step_times.get(step)?;
        let now = std::time::Instant::now();
        let end = next_step
            .and_then(|s| self.step_times.get(s))
            .unwrap_or(&now);
        Some(*end - *start)
    }
}

impl Default for DeploymentProgress {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_deployment_status_display() {
        assert_eq!(format!("{}", DeploymentStatus::Pending), "Pending");
        assert_eq!(
            format!("{}", DeploymentStatus::FetchingTemplates),
            "Fetching templates"
        );
        assert_eq!(
            format!("{}", DeploymentStatus::failed("render", "syntax error")),
            "Failed at render: syntax error"
        );
    }

    #[test]
    fn test_deployment_status_is_terminal() {
        assert!(!DeploymentStatus::Pending.is_terminal());
        assert!(!DeploymentStatus::Deploying.is_terminal());
        assert!(DeploymentStatus::Completed.is_terminal());
        assert!(DeploymentStatus::failed("test", "error").is_terminal());
    }

    #[test]
    fn test_deployment_status_serialization() {
        let status = DeploymentStatus::Failed {
            step: "render".to_string(),
            error: "template error".to_string(),
        };

        let json = serde_json::to_string(&status).unwrap();
        assert!(json.contains("failed"));
        assert!(json.contains("render"));
        assert!(json.contains("template error"));

        let parsed: DeploymentStatus = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, status);
    }

    #[test]
    fn test_deploy_request_builder() {
        let request = DeployRequest::new(
            "https://app.example.com",
            "My App",
            AgentId("agent-1".to_string()),
            "project-123",
            "production",
        )
        .with_image("nginx", "1.21")
        .with_variable("HTTP_PORT", "8080")
        .with_secret_ref("DB_PASSWORD");

        assert_eq!(request.uri, "https://app.example.com");
        assert_eq!(request.images.len(), 1);
        assert_eq!(
            request.variables.get("HTTP_PORT"),
            Some(&"8080".to_string())
        );
        assert!(request.secret_refs.contains(&"DB_PASSWORD".to_string()));
    }

    #[test]
    fn test_deploy_result() {
        let result = DeployResult::success("services:\n  web:\n    image: nginx")
            .with_message("Deployed successfully");

        assert!(result.success);
        assert!(result.compose_yml.contains("nginx"));
        assert_eq!(result.message, Some("Deployed successfully".to_string()));
    }

    #[test]
    fn test_deployment_progress() {
        let mut progress = DeploymentProgress::new();

        assert!(matches!(progress.status, DeploymentStatus::Pending));

        progress.update_status(DeploymentStatus::FetchingTemplates);
        assert!(matches!(
            progress.status,
            DeploymentStatus::FetchingTemplates
        ));
        assert!(progress.step_times.contains_key("fetch_templates"));

        progress.update_status(DeploymentStatus::Completed);
        assert!(progress.elapsed().as_nanos() > 0);
    }
}
