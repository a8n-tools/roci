//! Application management API endpoints.

use actix_web::{web, HttpResponse, ResponseError};
use serde::{Deserialize, Serialize};
use tracing::{info, warn};
use uuid::Uuid;

use crate::db::{ApplicationStatus, CreateApplication};
use crate::server::state::AppState;
use crate::types::{AgentId, ServerMessage};

use super::error::{ApiError, SuccessResponse};

/// Application response for API.
#[derive(Debug, Serialize)]
pub struct ApplicationResponse {
    pub id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub status: String,
    pub agent_id: Option<Uuid>,
    pub created_at: String,
    pub updated_at: String,
}

/// List of applications response.
#[derive(Debug, Serialize)]
pub struct ApplicationListResponse {
    pub applications: Vec<ApplicationResponse>,
    pub total: usize,
}

/// Request body for creating an application.
#[derive(Debug, Deserialize)]
pub struct CreateApplicationRequest {
    /// Unique name for the application
    pub name: String,
    /// Optional description
    pub description: Option<String>,
    /// Docker Compose YAML content
    pub compose_yaml: String,
    /// Agent to deploy to (optional, can be assigned later)
    pub agent_id: Option<Uuid>,
}

/// Request body for updating an application.
#[derive(Debug, Deserialize)]
pub struct UpdateApplicationRequest {
    /// Updated description
    pub description: Option<String>,
    /// Updated compose YAML
    pub compose_yaml: Option<String>,
}

/// Request body for deploying an application.
#[derive(Debug, Deserialize)]
pub struct DeployRequest {
    /// Target agent ID (required if not already assigned)
    pub agent_id: Option<Uuid>,
    /// Secrets to inject during deployment
    #[serde(default)]
    pub secrets: Vec<SecretInput>,
}

/// Secret input for deployment.
#[derive(Debug, Deserialize)]
pub struct SecretInput {
    pub name: String,
    pub value: String,
}

/// Confirmation for deleting an application.
#[derive(Debug, Deserialize)]
pub struct DeleteConfirmation {
    /// Must match application name to confirm deletion
    pub confirm_name: String,
}

/// GET /api/v1/applications
///
/// List all applications.
pub async fn list(state: web::Data<AppState>) -> HttpResponse {
    match state.app_repo.list().await {
        Ok(apps) => {
            let responses: Vec<ApplicationResponse> = apps
                .into_iter()
                .map(|a| ApplicationResponse {
                    id: a.id,
                    name: a.name,
                    description: a.description,
                    status: a.status,
                    agent_id: a.agent_id,
                    created_at: a.created_at.to_rfc3339(),
                    updated_at: a.updated_at.to_rfc3339(),
                })
                .collect();

            let total = responses.len();
            HttpResponse::Ok().json(ApplicationListResponse {
                applications: responses,
                total,
            })
        }
        Err(e) => {
            warn!("Failed to list applications: {}", e);
            ApiError::internal(e.to_string()).error_response()
        }
    }
}

/// GET /api/v1/applications/{id}
///
/// Get a specific application by ID.
pub async fn get(path: web::Path<Uuid>, state: web::Data<AppState>) -> HttpResponse {
    let id = path.into_inner();

    match state.app_repo.find_by_id(id).await {
        Ok(Some(app)) => HttpResponse::Ok().json(ApplicationResponse {
            id: app.id,
            name: app.name,
            description: app.description,
            status: app.status,
            agent_id: app.agent_id,
            created_at: app.created_at.to_rfc3339(),
            updated_at: app.updated_at.to_rfc3339(),
        }),
        Ok(None) => ApiError::not_found("Application").error_response(),
        Err(e) => {
            warn!("Failed to get application {}: {}", id, e);
            ApiError::internal(e.to_string()).error_response()
        }
    }
}

/// POST /api/v1/applications
///
/// Create a new application.
pub async fn create(
    body: web::Json<CreateApplicationRequest>,
    state: web::Data<AppState>,
) -> HttpResponse {
    // Validate name
    if body.name.is_empty() {
        return ApiError::validation("Application name cannot be empty").error_response();
    }

    // Validate compose YAML
    if body.compose_yaml.is_empty() {
        return ApiError::validation("Compose YAML cannot be empty").error_response();
    }

    // Check for duplicate name
    match state.app_repo.find_by_name(&body.name).await {
        Ok(Some(_)) => {
            return ApiError::conflict(format!(
                "Application with name '{}' already exists",
                body.name
            ))
            .error_response();
        }
        Err(e) => {
            warn!("Failed to check for duplicate name: {}", e);
            return ApiError::internal(e.to_string()).error_response();
        }
        Ok(None) => {}
    }

    // Validate agent exists if specified
    if let Some(agent_id) = body.agent_id {
        match state.agent_repo.find_by_id(agent_id).await {
            Ok(Some(agent)) => {
                if agent.status != "approved" {
                    return ApiError::bad_request(format!(
                        "Agent is not approved (status: {})",
                        agent.status
                    ))
                    .error_response();
                }
            }
            Ok(None) => {
                return ApiError::bad_request("Specified agent does not exist").error_response();
            }
            Err(e) => {
                warn!("Failed to validate agent: {}", e);
                return ApiError::internal(e.to_string()).error_response();
            }
        }
    }

    let create_app = CreateApplication {
        name: body.name.clone(),
        description: body.description.clone(),
        compose_yaml: body.compose_yaml.clone(),
        agent_id: body.agent_id,
    };

    match state.app_repo.create(&create_app).await {
        Ok(app) => {
            info!("Application '{}' created with ID {}", app.name, app.id);
            HttpResponse::Created().json(ApplicationResponse {
                id: app.id,
                name: app.name,
                description: app.description,
                status: app.status,
                agent_id: app.agent_id,
                created_at: app.created_at.to_rfc3339(),
                updated_at: app.updated_at.to_rfc3339(),
            })
        }
        Err(e) => {
            warn!("Failed to create application: {}", e);
            ApiError::internal(e.to_string()).error_response()
        }
    }
}

/// PUT /api/v1/applications/{id}
///
/// Update an application.
pub async fn update(
    path: web::Path<Uuid>,
    body: web::Json<UpdateApplicationRequest>,
    state: web::Data<AppState>,
) -> HttpResponse {
    let id = path.into_inner();

    // Check if application exists
    let app = match state.app_repo.find_by_id(id).await {
        Ok(Some(a)) => a,
        Ok(None) => return ApiError::not_found("Application").error_response(),
        Err(e) => {
            warn!("Failed to find application {}: {}", id, e);
            return ApiError::internal(e.to_string()).error_response();
        }
    };

    // Can't update a running application's compose YAML
    if body.compose_yaml.is_some() && app.status == "running" {
        return ApiError::conflict(
            "Cannot update compose YAML while application is running. Stop it first.",
        )
        .error_response();
    }

    let update = crate::db::applications::UpdateApplication {
        description: body.description.clone(),
        compose_yaml: body.compose_yaml.clone(),
        agent_id: None, // Agent assignment uses separate endpoint
    };

    match state.app_repo.update(id, &update).await {
        Ok(()) => {
            info!("Application {} updated", id);
            // Fetch updated application
            match state.app_repo.find_by_id(id).await {
                Ok(Some(updated)) => HttpResponse::Ok().json(ApplicationResponse {
                    id: updated.id,
                    name: updated.name,
                    description: updated.description,
                    status: updated.status,
                    agent_id: updated.agent_id,
                    created_at: updated.created_at.to_rfc3339(),
                    updated_at: updated.updated_at.to_rfc3339(),
                }),
                _ => HttpResponse::Ok().json(SuccessResponse::with_message("Application updated")),
            }
        }
        Err(e) => {
            warn!("Failed to update application {}: {}", id, e);
            ApiError::internal(e.to_string()).error_response()
        }
    }
}

/// POST /api/v1/applications/{id}/deploy
///
/// Deploy an application to an agent.
pub async fn deploy(
    path: web::Path<Uuid>,
    body: web::Json<DeployRequest>,
    state: web::Data<AppState>,
) -> HttpResponse {
    let id = path.into_inner();

    // Get the application
    let app = match state.app_repo.find_by_id(id).await {
        Ok(Some(a)) => a,
        Ok(None) => return ApiError::not_found("Application").error_response(),
        Err(e) => {
            warn!("Failed to find application {}: {}", id, e);
            return ApiError::internal(e.to_string()).error_response();
        }
    };

    // Determine target agent
    let agent_id = body.agent_id.or(app.agent_id);
    let agent_id = match agent_id {
        Some(id) => id,
        None => {
            return ApiError::bad_request(
                "No agent specified and application has no assigned agent",
            )
            .error_response();
        }
    };

    // Verify agent is connected
    let agent_key = AgentId(agent_id.to_string());
    let agents_lock = state.agents.read().await;
    let connected_agent = match agents_lock.get(&agent_key) {
        Some(a) => a,
        None => {
            return ApiError::bad_request("Target agent is not connected").error_response();
        }
    };

    // Build deploy message
    let secrets: Vec<crate::types::SecretRef> = body
        .secrets
        .iter()
        .map(|s| crate::types::SecretRef {
            name: s.name.clone(),
            value: s.value.clone(),
        })
        .collect();

    let deploy_msg = ServerMessage::Deploy {
        app_id: app.name.clone(),
        compose_yml: app.compose_yaml.clone(),
        secrets,
    };

    // Send deploy command to agent
    if let Err(e) = connected_agent.sender.send(deploy_msg).await {
        warn!("Failed to send deploy command to agent: {}", e);
        return ApiError::internal("Failed to send deploy command to agent").error_response();
    }

    drop(agents_lock);

    // Update application status and agent assignment
    if let Err(e) = state
        .app_repo
        .update_status(id, ApplicationStatus::Deploying)
        .await
    {
        warn!("Failed to update application status: {}", e);
    }

    if app.agent_id != Some(agent_id) {
        if let Err(e) = state.app_repo.assign_agent(id, Some(agent_id)).await {
            warn!("Failed to assign agent: {}", e);
        }
    }

    info!(
        "Deployment initiated for application '{}' to agent {}",
        app.name, agent_id
    );

    HttpResponse::Accepted().json(SuccessResponse::with_message("Deployment initiated"))
}

/// POST /api/v1/applications/{id}/stop
///
/// Stop a running application.
pub async fn stop(path: web::Path<Uuid>, state: web::Data<AppState>) -> HttpResponse {
    let id = path.into_inner();

    // Get the application
    let app = match state.app_repo.find_by_id(id).await {
        Ok(Some(a)) => a,
        Ok(None) => return ApiError::not_found("Application").error_response(),
        Err(e) => {
            warn!("Failed to find application {}: {}", id, e);
            return ApiError::internal(e.to_string()).error_response();
        }
    };

    let agent_id = match app.agent_id {
        Some(id) => id,
        None => {
            return ApiError::bad_request("Application has no assigned agent").error_response();
        }
    };

    // Send stop command to agent
    let agent_key = AgentId(agent_id.to_string());
    let agents_lock = state.agents.read().await;

    if let Some(agent) = agents_lock.get(&agent_key) {
        let stop_msg = ServerMessage::Stop {
            app_id: app.name.clone(),
        };

        if let Err(e) = agent.sender.send(stop_msg).await {
            warn!("Failed to send stop command to agent: {}", e);
            return ApiError::internal("Failed to send stop command to agent").error_response();
        }
    } else {
        return ApiError::bad_request("Agent is not connected").error_response();
    }

    drop(agents_lock);

    // Update status
    if let Err(e) = state
        .app_repo
        .update_status(id, ApplicationStatus::Stopped)
        .await
    {
        warn!("Failed to update application status: {}", e);
    }

    info!("Stop command sent for application '{}'", app.name);

    HttpResponse::Ok().json(SuccessResponse::with_message("Stop command sent"))
}

/// POST /api/v1/applications/{id}/start
///
/// Start a stopped application.
pub async fn start(path: web::Path<Uuid>, state: web::Data<AppState>) -> HttpResponse {
    let id = path.into_inner();

    // Get the application
    let app = match state.app_repo.find_by_id(id).await {
        Ok(Some(a)) => a,
        Ok(None) => return ApiError::not_found("Application").error_response(),
        Err(e) => {
            warn!("Failed to find application {}: {}", id, e);
            return ApiError::internal(e.to_string()).error_response();
        }
    };

    let agent_id = match app.agent_id {
        Some(id) => id,
        None => {
            return ApiError::bad_request("Application has no assigned agent").error_response();
        }
    };

    // Send start command to agent
    let agent_key = AgentId(agent_id.to_string());
    let agents_lock = state.agents.read().await;

    if let Some(agent) = agents_lock.get(&agent_key) {
        let start_msg = ServerMessage::Start {
            app_id: app.name.clone(),
        };

        if let Err(e) = agent.sender.send(start_msg).await {
            warn!("Failed to send start command to agent: {}", e);
            return ApiError::internal("Failed to send start command to agent").error_response();
        }
    } else {
        return ApiError::bad_request("Agent is not connected").error_response();
    }

    drop(agents_lock);

    // Update status
    if let Err(e) = state
        .app_repo
        .update_status(id, ApplicationStatus::Running)
        .await
    {
        warn!("Failed to update application status: {}", e);
    }

    info!("Start command sent for application '{}'", app.name);

    HttpResponse::Ok().json(SuccessResponse::with_message("Start command sent"))
}

/// DELETE /api/v1/applications/{id}
///
/// Delete an application.
pub async fn delete(
    path: web::Path<Uuid>,
    body: web::Json<DeleteConfirmation>,
    state: web::Data<AppState>,
) -> HttpResponse {
    let id = path.into_inner();

    // Get the application
    let app = match state.app_repo.find_by_id(id).await {
        Ok(Some(a)) => a,
        Ok(None) => return ApiError::not_found("Application").error_response(),
        Err(e) => {
            warn!("Failed to find application {}: {}", id, e);
            return ApiError::internal(e.to_string()).error_response();
        }
    };

    // Verify confirmation
    if body.confirm_name != app.name {
        return ApiError::bad_request(format!(
            "Confirmation name '{}' does not match application name '{}'",
            body.confirm_name, app.name
        ))
        .error_response();
    }

    // If running, send delete command to agent first
    if app.status == "running" {
        if let Some(agent_id) = app.agent_id {
            let agent_key = AgentId(agent_id.to_string());
            let agents_lock = state.agents.read().await;

            if let Some(agent) = agents_lock.get(&agent_key) {
                let delete_msg = ServerMessage::Delete {
                    app_id: app.name.clone(),
                };

                if let Err(e) = agent.sender.send(delete_msg).await {
                    warn!("Failed to send delete command to agent: {}", e);
                    // Continue with database deletion anyway
                }
            }
        }
    }

    // Delete from database
    match state.app_repo.delete(id).await {
        Ok(()) => {
            info!("Application '{}' ({}) deleted", app.name, id);
            HttpResponse::Ok().json(SuccessResponse::with_message("Application deleted"))
        }
        Err(e) => {
            warn!("Failed to delete application {}: {}", id, e);
            ApiError::internal(e.to_string()).error_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_application_response_serialization() {
        let response = ApplicationResponse {
            id: Uuid::new_v4(),
            name: "test-app".to_string(),
            description: Some("Test application".to_string()),
            status: "stopped".to_string(),
            agent_id: None,
            created_at: "2024-01-01T00:00:00Z".to_string(),
            updated_at: "2024-01-01T00:00:00Z".to_string(),
        };

        let json = serde_json::to_string(&response).unwrap();
        assert!(json.contains("\"name\":\"test-app\""));
        assert!(json.contains("\"status\":\"stopped\""));
    }

    #[test]
    fn test_create_application_request_deserialization() {
        let json = r#"{"name": "my-app", "compose_yaml": "version: '3'"}"#;
        let request: CreateApplicationRequest = serde_json::from_str(json).unwrap();
        assert_eq!(request.name, "my-app");
        assert!(request.description.is_none());
    }

    #[test]
    fn test_delete_confirmation_deserialization() {
        let json = r#"{"confirm_name": "my-app"}"#;
        let confirmation: DeleteConfirmation = serde_json::from_str(json).unwrap();
        assert_eq!(confirmation.confirm_name, "my-app");
    }
}
