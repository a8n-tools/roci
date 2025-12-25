//! Container web UI handlers.

use actix_web::{web, HttpResponse};
use askama::Template;
use uuid::Uuid;

use crate::server::state::AppState;
use crate::types::{AgentStatus, Container, ContainerState};

/// Version string for templates
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Container with agent info for display.
#[derive(Debug, Clone)]
pub struct ContainerWithAgent {
    pub container: Container,
    pub agent_id: Uuid,
    pub agent_hostname: String,
}

/// Container list template.
#[derive(Template)]
#[template(path = "server/containers/list.html")]
struct ContainerListTemplate {
    version: &'static str,
    active_page: &'static str,
    pending_count: usize,
    containers: Vec<ContainerWithAgent>,
    container_count: usize,
}

/// Container import template.
#[derive(Template)]
#[template(path = "server/containers/import.html")]
struct ContainerImportTemplate {
    version: &'static str,
    active_page: &'static str,
    pending_count: usize,
    containers: Vec<ContainerWithAgent>,
}

/// GET /containers - List all containers
pub async fn list(state: web::Data<AppState>) -> HttpResponse {
    // Collect containers from all connected agents
    // TODO: This should come from agent heartbeat data stored in state
    let containers: Vec<ContainerWithAgent> = Vec::new();
    let container_count = containers.len();

    let pending_count = state
        .agent_repo
        .count_by_status(AgentStatus::Pending)
        .await
        .unwrap_or(0) as usize;

    let template = ContainerListTemplate {
        version: VERSION,
        active_page: "containers",
        pending_count,
        containers,
        container_count,
    };

    match template.render() {
        Ok(body) => HttpResponse::Ok().content_type("text/html").body(body),
        Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
    }
}

/// GET /containers/import - Import containers form
pub async fn import_form(state: web::Data<AppState>) -> HttpResponse {
    // Get unmanaged containers (not associated with an application)
    // TODO: Implement this once we have container tracking
    let containers: Vec<ContainerWithAgent> = Vec::new();

    let pending_count = state
        .agent_repo
        .count_by_status(AgentStatus::Pending)
        .await
        .unwrap_or(0) as usize;

    let template = ContainerImportTemplate {
        version: VERSION,
        active_page: "containers",
        pending_count,
        containers,
    };

    match template.render() {
        Ok(body) => HttpResponse::Ok().content_type("text/html").body(body),
        Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
    }
}

/// POST /containers/import - Import selected containers
pub async fn import_submit(_state: web::Data<AppState>) -> HttpResponse {
    // TODO: Implement container import
    HttpResponse::SeeOther()
        .insert_header(("Location", "/containers"))
        .finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use crate::types::ContainerId;

    #[test]
    fn test_container_with_agent() {
        let container = Container {
            id: ContainerId("abc123".to_string()),
            name: "test-container".to_string(),
            image: "nginx:latest".to_string(),
            state: ContainerState::Running,
            compose_project: None,
            labels: HashMap::new(),
        };

        let item = ContainerWithAgent {
            container,
            agent_id: Uuid::new_v4(),
            agent_hostname: "host-1".to_string(),
        };

        assert_eq!(item.agent_hostname, "host-1");
    }
}
