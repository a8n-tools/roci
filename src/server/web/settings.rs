//! Settings web UI handlers.

use actix_web::{http::header, web, HttpResponse};
use askama::Template;
use uuid::Uuid;

use crate::server::state::AppState;
use crate::types::{AgentStatus, PolicyAction, PolicyMatchType};

/// GET /settings - Redirect to policies page
pub async fn index() -> HttpResponse {
    HttpResponse::Found()
        .insert_header((header::LOCATION, "/settings/policies"))
        .finish()
}

/// Version string for templates
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Policy view for templates.
#[derive(Debug, Clone)]
pub struct PolicyView {
    pub id: Uuid,
    pub name: String,
    pub priority: i32,
    pub match_type: PolicyMatchType,
    pub action: PolicyAction,
    pub enabled: bool,
    pub created_at: String,
}

/// Policies settings template.
#[derive(Template)]
#[template(path = "server/settings/policies.html")]
struct PoliciesTemplate {
    version: &'static str,
    active_page: &'static str,
    pending_count: usize,
    policies: Vec<PolicyView>,
}

/// GET /settings/policies - Policies management page
pub async fn policies(state: web::Data<AppState>) -> HttpResponse {
    let db_policies = state.policy_repo.list_ordered().await.unwrap_or_default();

    let policies: Vec<PolicyView> = db_policies
        .into_iter()
        .map(|p| PolicyView {
            id: p.id,
            name: p.name,
            priority: p.priority,
            match_type: p.match_type,
            action: p.action,
            enabled: p.enabled,
            created_at: p.created_at.format("%Y-%m-%d %H:%M").to_string(),
        })
        .collect();

    let pending_count = state
        .agent_repo
        .count_by_status(AgentStatus::Pending)
        .await
        .unwrap_or(0) as usize;

    let template = PoliciesTemplate {
        version: VERSION,
        active_page: "policies",
        pending_count,
        policies,
    };

    match template.render() {
        Ok(body) => HttpResponse::Ok().content_type("text/html").body(body),
        Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_policy_view() {
        let policy = PolicyView {
            id: Uuid::new_v4(),
            name: "Test Policy".to_string(),
            priority: 10,
            match_type: PolicyMatchType::Any,
            action: PolicyAction::Approve,
            enabled: true,
            created_at: "2024-01-01 00:00".to_string(),
        };

        assert_eq!(policy.name, "Test Policy");
        assert!(policy.enabled);
    }
}
