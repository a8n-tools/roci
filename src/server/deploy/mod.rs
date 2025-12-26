//! Deployment orchestration for ROCI.
//!
//! This module provides the complete "Save and Deploy" flow that coordinates:
//! - Template fetching from Git repositories
//! - Secret and variable retrieval from Infisical
//! - Compose file rendering via Nickel
//! - Validation of rendered compose files
//! - Agent communication for deployment
//! - Application definition persistence
//!
//! ## Architecture
//!
//! The deployment system is organized into three main components:
//!
//! - **Steps** (`steps.rs`): Defines the deployment pipeline steps, request/response
//!   types, and progress tracking.
//!
//! - **Validator** (`validator.rs`): Validates rendered compose files for security
//!   and correctness before deployment.
//!
//! - **Orchestrator** (`orchestrator.rs`): Coordinates the full deployment pipeline,
//!   handling all 8 steps of the atomic "Save and Deploy" operation.
//!
//! ## Usage
//!
//! ```rust,ignore
//! use roci::server::deploy::{DeploymentOrchestrator, DeployRequest, OrchestratorConfig};
//!
//! // Create the orchestrator
//! let config = OrchestratorConfig::new("project-id", "production");
//! let mut orchestrator = DeploymentOrchestrator::new(
//!     templates,
//!     infisical,
//!     agents,
//!     config,
//! );
//!
//! // Create a deployment request
//! let request = DeployRequest::new(
//!     "https://blog.example.com",
//!     "Blog",
//!     agent_id,
//!     "project-id",
//!     "production",
//! )
//! .with_image("nginx", "1.21")
//! .with_variable("HTTP_PORT", "8080")
//! .with_secret_ref("DB_PASSWORD");
//!
//! // Execute the deployment
//! let result = orchestrator.deploy(request).await?;
//! ```
//!
//! ## Deployment Pipeline
//!
//! The deployment pipeline consists of 8 atomic steps:
//!
//! 1. **Fetch Templates**: Retrieve image templates from the Git repository
//! 2. **Fetch Secrets**: Get secrets and variables from Infisical
//! 3. **Render Compose**: Use Nickel to render the compose.yml with variables
//! 4. **Validate Compose**: Ensure the rendered file is valid and secure
//! 5. **Check Agent**: Verify the target agent is connected and responsive
//! 6. **Send Deploy**: Send the deployment command to the agent
//! 7. **Await Result**: Wait for deployment confirmation (async)
//! 8. **Save Definition**: Persist the application definition to Infisical
//!
//! If any step fails, the deployment is aborted and an error is returned
//! indicating which step failed.

pub mod orchestrator;
pub mod steps;
pub mod validator;

pub use orchestrator::{DeploymentOrchestrator, OrchestratorConfig};
pub use steps::{DeployRequest, DeployResult, DeploymentProgress, DeploymentStatus, ImageRef};
pub use validator::{validate_compose, validate_compose_with_options, ValidationOptions};
