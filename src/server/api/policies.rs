//! Policy management API endpoints.

use actix_web::{web, HttpResponse, ResponseError};
use serde::{Deserialize, Serialize};
use tracing::{info, warn};
use uuid::Uuid;

use crate::server::state::AppState;
use crate::types::{ApprovalPolicy, PolicyAction, PolicyMatchType};

use super::error::{ApiError, SuccessResponse};

/// Policy response for API.
#[derive(Debug, Serialize)]
pub struct PolicyResponse {
    pub id: Uuid,
    pub name: String,
    pub priority: i32,
    pub match_type: PolicyMatchType,
    pub action: PolicyAction,
    pub enabled: bool,
    pub created_at: String,
}

impl From<ApprovalPolicy> for PolicyResponse {
    fn from(p: ApprovalPolicy) -> Self {
        PolicyResponse {
            id: p.id,
            name: p.name,
            priority: p.priority,
            match_type: p.match_type,
            action: p.action,
            enabled: p.enabled,
            created_at: p.created_at.to_rfc3339(),
        }
    }
}

/// List of policies response.
#[derive(Debug, Serialize)]
pub struct PolicyListResponse {
    pub policies: Vec<PolicyResponse>,
    pub total: usize,
}

/// Request body for creating a policy.
#[derive(Debug, Deserialize)]
pub struct CreatePolicyRequest {
    /// Human-readable name for the policy
    pub name: String,
    /// Priority (lower = higher priority)
    pub priority: i32,
    /// Match condition
    pub match_type: PolicyMatchType,
    /// Action to take when matched
    pub action: PolicyAction,
    /// Whether the policy is enabled
    #[serde(default = "default_enabled")]
    pub enabled: bool,
}

fn default_enabled() -> bool {
    true
}

/// Request body for updating a policy.
#[derive(Debug, Deserialize)]
pub struct UpdatePolicyRequest {
    /// Updated name
    pub name: Option<String>,
    /// Updated priority
    pub priority: Option<i32>,
    /// Updated enabled status
    pub enabled: Option<bool>,
}

/// GET /api/v1/policies
///
/// List all policies ordered by priority.
pub async fn list(state: web::Data<AppState>) -> HttpResponse {
    match state.policy_repo.list_ordered().await {
        Ok(policies) => {
            let responses: Vec<PolicyResponse> = policies.into_iter().map(Into::into).collect();
            let total = responses.len();
            HttpResponse::Ok().json(PolicyListResponse {
                policies: responses,
                total,
            })
        }
        Err(e) => {
            warn!("Failed to list policies: {}", e);
            ApiError::internal(e.to_string()).error_response()
        }
    }
}

/// GET /api/v1/policies/{id}
///
/// Get a specific policy by ID.
pub async fn get(path: web::Path<Uuid>, state: web::Data<AppState>) -> HttpResponse {
    let id = path.into_inner();

    match state.policy_repo.find_by_id(id).await {
        Ok(Some(policy)) => HttpResponse::Ok().json(PolicyResponse::from(policy)),
        Ok(None) => ApiError::not_found("Policy").error_response(),
        Err(e) => {
            warn!("Failed to get policy {}: {}", id, e);
            ApiError::internal(e.to_string()).error_response()
        }
    }
}

/// POST /api/v1/policies
///
/// Create a new policy.
pub async fn create(
    body: web::Json<CreatePolicyRequest>,
    state: web::Data<AppState>,
) -> HttpResponse {
    // Validate name
    if body.name.is_empty() {
        return ApiError::validation("Policy name cannot be empty").error_response();
    }

    // Validate match type specific fields
    if let PolicyMatchType::Cidr { ref network } = body.match_type {
        if network.parse::<ipnet::IpNet>().is_err() {
            return ApiError::validation(format!("Invalid CIDR network: {}", network))
                .error_response();
        }
    }

    let policy = ApprovalPolicy {
        id: Uuid::new_v4(),
        name: body.name.clone(),
        priority: body.priority,
        match_type: body.match_type.clone(),
        action: body.action,
        enabled: body.enabled,
        created_at: chrono::Utc::now(),
    };

    match state.policy_repo.create(&policy).await {
        Ok(created) => {
            info!(
                "Policy '{}' created with ID {} (priority {})",
                created.name, created.id, created.priority
            );

            // Reload policies in evaluator
            if let Err(e) = state.reload_policies().await {
                warn!("Failed to reload policies after create: {}", e);
            }

            HttpResponse::Created().json(PolicyResponse::from(created))
        }
        Err(e) => {
            warn!("Failed to create policy: {}", e);
            ApiError::internal(e.to_string()).error_response()
        }
    }
}

/// PUT /api/v1/policies/{id}/priority
///
/// Update a policy's priority.
pub async fn update_priority(
    path: web::Path<Uuid>,
    body: web::Json<UpdatePriorityRequest>,
    state: web::Data<AppState>,
) -> HttpResponse {
    let id = path.into_inner();

    match state.policy_repo.update_priority(id, body.priority).await {
        Ok(()) => {
            info!("Policy {} priority updated to {}", id, body.priority);

            // Reload policies in evaluator
            if let Err(e) = state.reload_policies().await {
                warn!("Failed to reload policies after priority update: {}", e);
            }

            HttpResponse::Ok().json(SuccessResponse::with_message("Priority updated"))
        }
        Err(e) => {
            if e.to_string().contains("not found") {
                return ApiError::not_found("Policy").error_response();
            }
            warn!("Failed to update policy {} priority: {}", id, e);
            ApiError::internal(e.to_string()).error_response()
        }
    }
}

/// Request body for updating priority.
#[derive(Debug, Deserialize)]
pub struct UpdatePriorityRequest {
    pub priority: i32,
}

/// POST /api/v1/policies/{id}/enable
///
/// Enable a policy.
pub async fn enable(path: web::Path<Uuid>, state: web::Data<AppState>) -> HttpResponse {
    let id = path.into_inner();

    match state.policy_repo.set_enabled(id, true).await {
        Ok(()) => {
            info!("Policy {} enabled", id);

            // Reload policies in evaluator
            if let Err(e) = state.reload_policies().await {
                warn!("Failed to reload policies after enable: {}", e);
            }

            HttpResponse::Ok().json(SuccessResponse::with_message("Policy enabled"))
        }
        Err(e) => {
            if e.to_string().contains("not found") {
                return ApiError::not_found("Policy").error_response();
            }
            warn!("Failed to enable policy {}: {}", id, e);
            ApiError::internal(e.to_string()).error_response()
        }
    }
}

/// POST /api/v1/policies/{id}/disable
///
/// Disable a policy.
pub async fn disable(path: web::Path<Uuid>, state: web::Data<AppState>) -> HttpResponse {
    let id = path.into_inner();

    match state.policy_repo.set_enabled(id, false).await {
        Ok(()) => {
            info!("Policy {} disabled", id);

            // Reload policies in evaluator
            if let Err(e) = state.reload_policies().await {
                warn!("Failed to reload policies after disable: {}", e);
            }

            HttpResponse::Ok().json(SuccessResponse::with_message("Policy disabled"))
        }
        Err(e) => {
            if e.to_string().contains("not found") {
                return ApiError::not_found("Policy").error_response();
            }
            warn!("Failed to disable policy {}: {}", id, e);
            ApiError::internal(e.to_string()).error_response()
        }
    }
}

/// DELETE /api/v1/policies/{id}
///
/// Delete a policy.
pub async fn delete(path: web::Path<Uuid>, state: web::Data<AppState>) -> HttpResponse {
    let id = path.into_inner();

    match state.policy_repo.delete(id).await {
        Ok(()) => {
            info!("Policy {} deleted", id);

            // Reload policies in evaluator
            if let Err(e) = state.reload_policies().await {
                warn!("Failed to reload policies after delete: {}", e);
            }

            HttpResponse::Ok().json(SuccessResponse::with_message("Policy deleted"))
        }
        Err(e) => {
            if e.to_string().contains("not found") {
                return ApiError::not_found("Policy").error_response();
            }
            warn!("Failed to delete policy {}: {}", id, e);
            ApiError::internal(e.to_string()).error_response()
        }
    }
}

/// POST /api/v1/policies/reload
///
/// Reload policies from the database into the evaluator.
pub async fn reload(state: web::Data<AppState>) -> HttpResponse {
    match state.reload_policies().await {
        Ok(()) => {
            info!("Policies reloaded");
            HttpResponse::Ok().json(SuccessResponse::with_message("Policies reloaded"))
        }
        Err(e) => {
            warn!("Failed to reload policies: {}", e);
            ApiError::internal(e.to_string()).error_response()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_policy_response_serialization() {
        let response = PolicyResponse {
            id: Uuid::new_v4(),
            name: "Test Policy".to_string(),
            priority: 10,
            match_type: PolicyMatchType::Cidr {
                network: "192.168.1.0/24".to_string(),
            },
            action: PolicyAction::Approve,
            enabled: true,
            created_at: "2024-01-01T00:00:00Z".to_string(),
        };

        let json = serde_json::to_string(&response).unwrap();
        assert!(json.contains("\"name\":\"Test Policy\""));
        assert!(json.contains("\"action\":\"approve\""));
    }

    #[test]
    fn test_create_policy_request_deserialization() {
        let json = r#"{
            "name": "Allow local",
            "priority": 10,
            "match_type": {"type": "cidr", "network": "192.168.1.0/24"},
            "action": "approve"
        }"#;

        let request: CreatePolicyRequest = serde_json::from_str(json).unwrap();
        assert_eq!(request.name, "Allow local");
        assert_eq!(request.priority, 10);
        assert!(request.enabled); // Default true
    }

    #[test]
    fn test_create_policy_request_with_enabled_false() {
        let json = r#"{
            "name": "Disabled policy",
            "priority": 100,
            "match_type": {"type": "any"},
            "action": "pending",
            "enabled": false
        }"#;

        let request: CreatePolicyRequest = serde_json::from_str(json).unwrap();
        assert!(!request.enabled);
    }
}
