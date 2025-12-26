//! Agent web UI handlers.

use actix_web::{web, HttpRequest, HttpResponse};
use askama::Template;
use std::collections::HashSet;
use uuid::Uuid;

use crate::server::state::AppState;
use crate::types::AgentStatus;

use super::dashboard::{AgentView, AppView};

/// Version string for templates
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Agent list template.
#[derive(Template)]
#[template(path = "server/agents/list.html")]
struct AgentListTemplate {
    version: &'static str,
    active_page: &'static str,
    pending_count: usize,
    agents: Vec<AgentView>,
}

/// Agent list partial template for HTMX requests.
#[derive(Template)]
#[template(path = "server/agents/list_content.html")]
struct AgentListPartialTemplate {
    agents: Vec<AgentView>,
}

/// Agent detail template.
#[derive(Template)]
#[template(path = "server/agents/detail.html")]
struct AgentDetailTemplate {
    version: &'static str,
    active_page: &'static str,
    pending_count: usize,
    agent: AgentView,
    applications: Vec<AppView>,
}

/// Pending agents template.
#[derive(Template)]
#[template(path = "server/agents/pending.html")]
struct PendingAgentsTemplate {
    version: &'static str,
    active_page: &'static str,
    pending_count: usize,
    pending_agents: Vec<AgentView>,
}

/// Pending agents partial template for HTMX requests.
#[derive(Template)]
#[template(path = "server/agents/pending_content.html")]
struct PendingAgentsPartialTemplate {
    pending_agents: Vec<AgentView>,
}

/// Agent card partial for HTMX updates.
#[derive(Template)]
#[template(path = "server/components/agent_card.html")]
struct AgentCardTemplate {
    agent: AgentView,
}

/// GET /agents - List all agents
pub async fn list(req: HttpRequest, state: web::Data<AppState>) -> HttpResponse {
    let is_htmx = req.headers().get("HX-Request").is_some();

    let connected_ids: HashSet<String> = state
        .agents
        .read()
        .await
        .keys()
        .map(|id| id.0.clone())
        .collect();

    let db_agents = state.agent_repo.list().await.unwrap_or_default();
    let pending_count = db_agents
        .iter()
        .filter(|a| a.status == AgentStatus::Pending.as_str())
        .count();

    let agents: Vec<AgentView> = db_agents
        .into_iter()
        .map(|a| AgentView {
            id: a.id,
            hostname: a.hostname,
            ip_address: a.ip_address.to_string(),
            status: a.status.clone(),
            volume_base: a.volume_base,
            last_seen: a.last_seen.map(|t| t.format("%Y-%m-%d %H:%M").to_string()),
            created_at: a.created_at.format("%Y-%m-%d %H:%M").to_string(),
            connected: connected_ids.contains(&a.id.to_string()),
        })
        .collect();

    if is_htmx {
        let template = AgentListPartialTemplate { agents };

        match template.render() {
            Ok(body) => HttpResponse::Ok().content_type("text/html").body(body),
            Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
        }
    } else {
        let template = AgentListTemplate {
            version: VERSION,
            active_page: "agents",
            pending_count,
            agents,
        };

        match template.render() {
            Ok(body) => HttpResponse::Ok().content_type("text/html").body(body),
            Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
        }
    }
}

/// GET /agents/pending - List pending agents
pub async fn pending(req: HttpRequest, state: web::Data<AppState>) -> HttpResponse {
    let is_htmx = req.headers().get("HX-Request").is_some();

    let db_agents = state
        .agent_repo
        .list_by_status(AgentStatus::Pending)
        .await
        .unwrap_or_default();

    let pending_count = db_agents.len();

    let pending_agents: Vec<AgentView> = db_agents
        .into_iter()
        .map(|a| AgentView {
            id: a.id,
            hostname: a.hostname,
            ip_address: a.ip_address.to_string(),
            status: a.status.clone(),
            volume_base: a.volume_base,
            last_seen: a.last_seen.map(|t| t.format("%Y-%m-%d %H:%M").to_string()),
            created_at: a.created_at.format("%Y-%m-%d %H:%M").to_string(),
            connected: false, // Pending agents are never connected
        })
        .collect();

    if is_htmx {
        let template = PendingAgentsPartialTemplate { pending_agents };

        match template.render() {
            Ok(body) => HttpResponse::Ok().content_type("text/html").body(body),
            Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
        }
    } else {
        let template = PendingAgentsTemplate {
            version: VERSION,
            active_page: "agents",
            pending_count,
            pending_agents,
        };

        match template.render() {
            Ok(body) => HttpResponse::Ok().content_type("text/html").body(body),
            Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
        }
    }
}

/// GET /agents/{id} - Agent detail page
pub async fn detail(path: web::Path<Uuid>, state: web::Data<AppState>) -> HttpResponse {
    let id = path.into_inner();

    let db_agent = match state.agent_repo.find_by_id(id).await {
        Ok(Some(agent)) => agent,
        Ok(None) => {
            return HttpResponse::NotFound().body("Agent not found");
        }
        Err(e) => {
            return HttpResponse::InternalServerError().body(format!("Database error: {}", e));
        }
    };

    let connected = state
        .agents
        .read()
        .await
        .contains_key(&crate::types::AgentId(id.to_string()));

    let agent = AgentView {
        id: db_agent.id,
        hostname: db_agent.hostname,
        ip_address: db_agent.ip_address.to_string(),
        status: db_agent.status.clone(),
        volume_base: db_agent.volume_base,
        last_seen: db_agent
            .last_seen
            .map(|t| t.format("%Y-%m-%d %H:%M").to_string()),
        created_at: db_agent.created_at.format("%Y-%m-%d %H:%M").to_string(),
        connected,
    };

    // Get applications for this agent
    let db_apps = state.app_repo.list_by_agent(id).await.unwrap_or_default();
    let applications: Vec<AppView> = db_apps
        .into_iter()
        .map(|a| AppView {
            id: a.id,
            name: a.name,
            description: a.description,
            status: a.status,
            agent_id: a.agent_id,
            agent_name: Some(agent.hostname.clone()),
            created_at: a.created_at.format("%Y-%m-%d %H:%M").to_string(),
            updated_at: a.updated_at.format("%Y-%m-%d %H:%M").to_string(),
        })
        .collect();

    // Count pending agents for sidebar
    let pending_count = state
        .agent_repo
        .count_by_status(AgentStatus::Pending)
        .await
        .unwrap_or(0) as usize;

    let template = AgentDetailTemplate {
        version: VERSION,
        active_page: "agents",
        pending_count,
        agent,
        applications,
    };

    match template.render() {
        Ok(body) => HttpResponse::Ok().content_type("text/html").body(body),
        Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
    }
}

/// POST /agents/{id}/approve - Approve an agent (HTMX)
pub async fn approve_htmx(path: web::Path<Uuid>, state: web::Data<AppState>) -> HttpResponse {
    let id = path.into_inner();

    // Update status in database
    if let Err(e) = state
        .agent_repo
        .update_status(id, AgentStatus::Approved)
        .await
    {
        return HttpResponse::InternalServerError().body(format!("Failed to approve: {}", e));
    }

    // Return updated agent card or empty response
    match state.agent_repo.find_by_id(id).await {
        Ok(Some(db_agent)) => {
            let connected = state
                .agents
                .read()
                .await
                .contains_key(&crate::types::AgentId(id.to_string()));

            let agent = AgentView {
                id: db_agent.id,
                hostname: db_agent.hostname,
                ip_address: db_agent.ip_address.to_string(),
                status: db_agent.status,
                volume_base: db_agent.volume_base,
                last_seen: db_agent
                    .last_seen
                    .map(|t| t.format("%Y-%m-%d %H:%M").to_string()),
                created_at: db_agent.created_at.format("%Y-%m-%d %H:%M").to_string(),
                connected,
            };

            let template = AgentCardTemplate { agent };
            match template.render() {
                Ok(body) => HttpResponse::Ok().content_type("text/html").body(body),
                Err(e) => {
                    HttpResponse::InternalServerError().body(format!("Template error: {}", e))
                }
            }
        }
        Ok(None) => HttpResponse::Ok().body(""),
        Err(e) => HttpResponse::InternalServerError().body(format!("Database error: {}", e)),
    }
}

/// POST /agents/{id}/reject - Reject an agent (HTMX)
pub async fn reject_htmx(path: web::Path<Uuid>, state: web::Data<AppState>) -> HttpResponse {
    let id = path.into_inner();

    // Update status in database
    if let Err(e) = state
        .agent_repo
        .update_status(id, AgentStatus::Rejected)
        .await
    {
        return HttpResponse::InternalServerError().body(format!("Failed to reject: {}", e));
    }

    // Return empty response (card is removed from pending list)
    HttpResponse::Ok().body("")
}

/// DELETE /agents/{id} - Delete an agent (HTMX)
pub async fn delete_htmx(path: web::Path<Uuid>, state: web::Data<AppState>) -> HttpResponse {
    let id = path.into_inner();

    // Unregister from connected agents
    state
        .unregister_agent(&crate::types::AgentId(id.to_string()))
        .await;

    // Delete from database
    if let Err(e) = state.agent_repo.delete(id).await {
        return HttpResponse::InternalServerError().body(format!("Failed to delete: {}", e));
    }

    HttpResponse::Ok().body("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_agent_view() {
        let agent = AgentView {
            id: Uuid::new_v4(),
            hostname: "test-host".to_string(),
            ip_address: "192.168.1.1".to_string(),
            status: "approved".to_string(),
            volume_base: "/var/lib/roci".to_string(),
            last_seen: Some("2024-01-01 00:00".to_string()),
            created_at: "2024-01-01 00:00".to_string(),
            connected: true,
        };

        assert_eq!(agent.hostname, "test-host");
        assert!(agent.connected);
    }
}
