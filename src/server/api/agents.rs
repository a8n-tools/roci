//! Agent management API endpoints.

use actix_web::{web, HttpResponse, ResponseError};
use serde::{Deserialize, Serialize};
use tracing::{info, warn};
use uuid::Uuid;

use crate::server::state::AppState;
use crate::types::AgentStatus;

use super::error::{ApiError, SuccessResponse};

/// Agent response for API.
#[derive(Debug, Serialize)]
pub struct AgentResponse {
    pub id: Uuid,
    pub hostname: String,
    pub ip_address: String,
    pub status: String,
    pub volume_base: String,
    pub last_seen: Option<String>,
    pub created_at: String,
    pub connected: bool,
}

/// List of agents response.
#[derive(Debug, Serialize)]
pub struct AgentListResponse {
    pub agents: Vec<AgentResponse>,
    pub total: usize,
}

/// GET /api/v1/agents
///
/// List all agents.
pub async fn list(state: web::Data<AppState>) -> HttpResponse {
    match state.agent_repo.list().await {
        Ok(agents) => {
            // Check which agents are currently connected
            let connected_ids: std::collections::HashSet<_> = state
                .agents
                .read()
                .await
                .keys()
                .map(|id| id.0.clone())
                .collect();

            let responses: Vec<AgentResponse> = agents
                .into_iter()
                .map(|a| AgentResponse {
                    id: a.id,
                    hostname: a.hostname,
                    ip_address: a.ip_address.to_string(),
                    status: a.status.clone(),
                    volume_base: a.volume_base,
                    last_seen: a.last_seen.map(|t| t.to_rfc3339()),
                    created_at: a.created_at.to_rfc3339(),
                    connected: connected_ids.contains(&a.id.to_string()),
                })
                .collect();

            let total = responses.len();
            HttpResponse::Ok().json(AgentListResponse {
                agents: responses,
                total,
            })
        }
        Err(e) => {
            warn!("Failed to list agents: {}", e);
            ApiError::internal(e.to_string()).error_response()
        }
    }
}

/// GET /api/v1/agents/{id}
///
/// Get a specific agent by ID.
pub async fn get(path: web::Path<Uuid>, state: web::Data<AppState>) -> HttpResponse {
    let id = path.into_inner();

    match state.agent_repo.find_by_id(id).await {
        Ok(Some(agent)) => {
            let connected = state
                .agents
                .read()
                .await
                .contains_key(&crate::types::AgentId(id.to_string()));

            HttpResponse::Ok().json(AgentResponse {
                id: agent.id,
                hostname: agent.hostname,
                ip_address: agent.ip_address.to_string(),
                status: agent.status,
                volume_base: agent.volume_base,
                last_seen: agent.last_seen.map(|t| t.to_rfc3339()),
                created_at: agent.created_at.to_rfc3339(),
                connected,
            })
        }
        Ok(None) => ApiError::not_found("Agent").error_response(),
        Err(e) => {
            warn!("Failed to get agent {}: {}", id, e);
            ApiError::internal(e.to_string()).error_response()
        }
    }
}

/// Request body for rejecting an agent.
#[derive(Debug, Deserialize)]
pub struct RejectRequest {
    /// Optional reason for rejection
    pub reason: Option<String>,
}

/// POST /api/v1/agents/{id}/approve
///
/// Approve a pending agent.
pub async fn approve(path: web::Path<Uuid>, state: web::Data<AppState>) -> HttpResponse {
    let id = path.into_inner();

    // First check if agent exists and is pending
    match state.agent_repo.find_by_id(id).await {
        Ok(Some(agent)) => {
            if agent.status != "pending" {
                return ApiError::conflict(format!(
                    "Agent is not pending (current status: {})",
                    agent.status
                ))
                .error_response();
            }
        }
        Ok(None) => return ApiError::not_found("Agent").error_response(),
        Err(e) => {
            warn!("Failed to find agent {}: {}", id, e);
            return ApiError::internal(e.to_string()).error_response();
        }
    }

    // Update status to approved
    match state
        .agent_repo
        .update_status(id, AgentStatus::Approved)
        .await
    {
        Ok(()) => {
            info!("Agent {} approved via API", id);
            HttpResponse::Ok().json(SuccessResponse::with_message("Agent approved"))
        }
        Err(e) => {
            warn!("Failed to approve agent {}: {}", id, e);
            ApiError::internal(e.to_string()).error_response()
        }
    }
}

/// POST /api/v1/agents/{id}/reject
///
/// Reject a pending agent.
pub async fn reject(
    path: web::Path<Uuid>,
    body: Option<web::Json<RejectRequest>>,
    state: web::Data<AppState>,
) -> HttpResponse {
    let id = path.into_inner();
    let reason = body
        .map(|b| b.reason.clone())
        .flatten()
        .unwrap_or_else(|| "Rejected by administrator".to_string());

    // First check if agent exists and is pending
    match state.agent_repo.find_by_id(id).await {
        Ok(Some(agent)) => {
            if agent.status != "pending" {
                return ApiError::conflict(format!(
                    "Agent is not pending (current status: {})",
                    agent.status
                ))
                .error_response();
            }
        }
        Ok(None) => return ApiError::not_found("Agent").error_response(),
        Err(e) => {
            warn!("Failed to find agent {}: {}", id, e);
            return ApiError::internal(e.to_string()).error_response();
        }
    }

    // Update status to rejected
    match state
        .agent_repo
        .update_status(id, AgentStatus::Rejected)
        .await
    {
        Ok(()) => {
            info!("Agent {} rejected via API: {}", id, reason);
            HttpResponse::Ok().json(SuccessResponse::with_message("Agent rejected"))
        }
        Err(e) => {
            warn!("Failed to reject agent {}: {}", id, e);
            ApiError::internal(e.to_string()).error_response()
        }
    }
}

/// DELETE /api/v1/agents/{id}
///
/// Delete an agent from the system.
pub async fn delete(path: web::Path<Uuid>, state: web::Data<AppState>) -> HttpResponse {
    let id = path.into_inner();

    // Check if agent exists
    match state.agent_repo.find_by_id(id).await {
        Ok(Some(_)) => {}
        Ok(None) => return ApiError::not_found("Agent").error_response(),
        Err(e) => {
            warn!("Failed to find agent {}: {}", id, e);
            return ApiError::internal(e.to_string()).error_response();
        }
    }

    // Remove from connected agents if present
    state
        .unregister_agent(&crate::types::AgentId(id.to_string()))
        .await;

    // Delete from database
    match state.agent_repo.delete(id).await {
        Ok(()) => {
            info!("Agent {} deleted via API", id);
            HttpResponse::Ok().json(SuccessResponse::with_message("Agent deleted"))
        }
        Err(e) => {
            warn!("Failed to delete agent {}: {}", id, e);
            ApiError::internal(e.to_string()).error_response()
        }
    }
}

/// GET /api/v1/agents/pending
///
/// List agents pending approval.
pub async fn list_pending(state: web::Data<AppState>) -> HttpResponse {
    match state.agent_repo.list_by_status(AgentStatus::Pending).await {
        Ok(agents) => {
            let responses: Vec<AgentResponse> = agents
                .into_iter()
                .map(|a| AgentResponse {
                    id: a.id,
                    hostname: a.hostname,
                    ip_address: a.ip_address.to_string(),
                    status: a.status,
                    volume_base: a.volume_base,
                    last_seen: a.last_seen.map(|t| t.to_rfc3339()),
                    created_at: a.created_at.to_rfc3339(),
                    connected: false, // Pending agents aren't connected
                })
                .collect();

            let total = responses.len();
            HttpResponse::Ok().json(AgentListResponse {
                agents: responses,
                total,
            })
        }
        Err(e) => {
            warn!("Failed to list pending agents: {}", e);
            ApiError::internal(e.to_string()).error_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_agent_response_serialization() {
        let response = AgentResponse {
            id: Uuid::new_v4(),
            hostname: "test-host".to_string(),
            ip_address: "192.168.1.1".to_string(),
            status: "approved".to_string(),
            volume_base: "/var/lib/roci".to_string(),
            last_seen: Some("2024-01-01T00:00:00Z".to_string()),
            created_at: "2024-01-01T00:00:00Z".to_string(),
            connected: true,
        };

        let json = serde_json::to_string(&response).unwrap();
        assert!(json.contains("\"hostname\":\"test-host\""));
        assert!(json.contains("\"connected\":true"));
    }

    #[test]
    fn test_agent_list_response() {
        let list = AgentListResponse {
            agents: vec![],
            total: 0,
        };

        let json = serde_json::to_string(&list).unwrap();
        assert!(json.contains("\"total\":0"));
    }
}
