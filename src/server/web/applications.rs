//! Application web UI handlers.

use actix_web::{web, HttpRequest, HttpResponse};
use askama::Template;
use serde::Deserialize;
use uuid::Uuid;

use crate::db::applications::{ApplicationStatus, CreateApplication, UpdateApplication};
use crate::server::state::AppState;
use crate::types::{AgentStatus, Container, ContainerState};

use super::dashboard::AppView;

/// Version string for templates
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Agent option for select dropdowns.
#[derive(Debug, Clone)]
pub struct AgentOption {
    pub id: Uuid,
    pub hostname: String,
    pub ip_address: String,
    pub selected: bool,
}

/// Template info for template selector.
#[derive(Debug, Clone)]
pub struct TemplateInfo {
    pub name: String,
    pub version: String,
}

/// Application detail view with additional fields.
#[derive(Debug, Clone)]
pub struct ApplicationDetailView {
    pub id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub compose_yaml: String,
    pub status: String,
    pub agent_id: Option<Uuid>,
    pub created_at: String,
    pub updated_at: String,
}

/// Application list template.
#[derive(Template)]
#[template(path = "server/applications/list.html")]
struct ApplicationListTemplate {
    version: &'static str,
    active_page: &'static str,
    pending_count: usize,
    applications: Vec<AppView>,
}

/// Application list partial template for HTMX requests.
#[derive(Template)]
#[template(path = "server/applications/list_content.html")]
struct ApplicationListPartialTemplate {
    applications: Vec<AppView>,
}

/// Application detail template.
#[derive(Template)]
#[template(path = "server/applications/detail.html")]
struct ApplicationDetailTemplate {
    version: &'static str,
    active_page: &'static str,
    pending_count: usize,
    application: ApplicationDetailView,
    agent_name: Option<String>,
    containers: Vec<Container>,
}

/// New application template.
#[derive(Template)]
#[template(path = "server/applications/new.html")]
struct NewApplicationTemplate {
    version: &'static str,
    active_page: &'static str,
    pending_count: usize,
    agents: Vec<AgentOption>,
    templates: Vec<TemplateInfo>,
}

/// Edit application template.
#[derive(Template)]
#[template(path = "server/applications/edit.html")]
struct EditApplicationTemplate {
    version: &'static str,
    active_page: &'static str,
    pending_count: usize,
    application: ApplicationDetailView,
    agents: Vec<AgentOption>,
}

/// Form data for creating an application.
#[derive(Debug, Deserialize)]
pub struct CreateAppForm {
    pub name: String,
    pub description: Option<String>,
    pub agent_id: Option<String>,
    pub compose_yaml: String,
}

/// Form data for updating an application.
#[derive(Debug, Deserialize)]
pub struct UpdateAppForm {
    pub description: Option<String>,
    pub agent_id: Option<String>,
    pub compose_yaml: String,
}

/// GET /applications - List all applications
pub async fn list(req: HttpRequest, state: web::Data<AppState>) -> HttpResponse {
    let is_htmx = req.headers().get("HX-Request").is_some();

    let db_apps = state.app_repo.list().await.unwrap_or_default();

    // Get agent names
    let agent_names: std::collections::HashMap<Uuid, String> = state
        .agent_repo
        .list()
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|a| (a.id, a.hostname))
        .collect();

    let applications: Vec<AppView> = db_apps
        .into_iter()
        .map(|a| AppView {
            id: a.id,
            name: a.name,
            description: a.description,
            status: a.status,
            agent_id: a.agent_id,
            agent_name: a.agent_id.and_then(|id| agent_names.get(&id).cloned()),
            created_at: a.created_at.format("%Y-%m-%d %H:%M").to_string(),
            updated_at: a.updated_at.format("%Y-%m-%d %H:%M").to_string(),
        })
        .collect();

    if is_htmx {
        let template = ApplicationListPartialTemplate { applications };

        match template.render() {
            Ok(body) => HttpResponse::Ok().content_type("text/html").body(body),
            Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
        }
    } else {
        let pending_count = state
            .agent_repo
            .count_by_status(AgentStatus::Pending)
            .await
            .unwrap_or(0) as usize;

        let template = ApplicationListTemplate {
            version: VERSION,
            active_page: "applications",
            pending_count,
            applications,
        };

        match template.render() {
            Ok(body) => HttpResponse::Ok().content_type("text/html").body(body),
            Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
        }
    }
}

/// GET /applications/new - New application form
pub async fn new_form(req: HttpRequest, state: web::Data<AppState>) -> HttpResponse {
    // Check for preselected agent from query string
    let selected_agent = req.query_string().split('&').find_map(|pair| {
        let mut parts = pair.split('=');
        if parts.next() == Some("agent") {
            parts.next().and_then(|v| Uuid::parse_str(v).ok())
        } else {
            None
        }
    });

    // Get approved agents for dropdown
    let db_agents = state
        .agent_repo
        .list_by_status(AgentStatus::Approved)
        .await
        .unwrap_or_default();

    let agents: Vec<AgentOption> = db_agents
        .into_iter()
        .map(|a| {
            let selected = selected_agent == Some(a.id);
            AgentOption {
                id: a.id,
                hostname: a.hostname,
                ip_address: a.ip_address.to_string(),
                selected,
            }
        })
        .collect();

    let pending_count = state
        .agent_repo
        .count_by_status(AgentStatus::Pending)
        .await
        .unwrap_or(0) as usize;

    // Empty templates list initially - user can add via template selector
    let templates: Vec<TemplateInfo> = Vec::new();

    let template = NewApplicationTemplate {
        version: VERSION,
        active_page: "applications",
        pending_count,
        agents,
        templates,
    };

    match template.render() {
        Ok(body) => HttpResponse::Ok().content_type("text/html").body(body),
        Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
    }
}

/// POST /applications - Create new application
pub async fn create(form: web::Form<CreateAppForm>, state: web::Data<AppState>) -> HttpResponse {
    let agent_id = form
        .agent_id
        .as_ref()
        .filter(|s| !s.is_empty())
        .and_then(|s| Uuid::parse_str(s).ok());

    let create_app = CreateApplication {
        name: form.name.clone(),
        description: form.description.clone().filter(|s| !s.is_empty()),
        compose_yaml: form.compose_yaml.clone(),
        agent_id,
    };

    match state.app_repo.create(&create_app).await {
        Ok(app) => HttpResponse::SeeOther()
            .insert_header(("Location", format!("/applications/{}", app.id)))
            .finish(),
        Err(e) => HttpResponse::InternalServerError().body(format!("Failed to create: {}", e)),
    }
}

/// GET /applications/{id} - Application detail
pub async fn detail(path: web::Path<Uuid>, state: web::Data<AppState>) -> HttpResponse {
    let id = path.into_inner();

    let db_app = match state.app_repo.find_by_id(id).await {
        Ok(Some(app)) => app,
        Ok(None) => {
            return HttpResponse::NotFound().body("Application not found");
        }
        Err(e) => {
            return HttpResponse::InternalServerError().body(format!("Database error: {}", e));
        }
    };

    let application = ApplicationDetailView {
        id: db_app.id,
        name: db_app.name,
        description: db_app.description,
        compose_yaml: db_app.compose_yaml,
        status: db_app.status,
        agent_id: db_app.agent_id,
        created_at: db_app.created_at.format("%Y-%m-%d %H:%M").to_string(),
        updated_at: db_app.updated_at.format("%Y-%m-%d %H:%M").to_string(),
    };

    // Get agent name
    let agent_name = if let Some(agent_id) = db_app.agent_id {
        state
            .agent_repo
            .find_by_id(agent_id)
            .await
            .ok()
            .flatten()
            .map(|a| a.hostname)
    } else {
        None
    };

    // TODO: Get containers from agent heartbeat data
    let containers: Vec<Container> = Vec::new();

    let pending_count = state
        .agent_repo
        .count_by_status(AgentStatus::Pending)
        .await
        .unwrap_or(0) as usize;

    let template = ApplicationDetailTemplate {
        version: VERSION,
        active_page: "applications",
        pending_count,
        application,
        agent_name,
        containers,
    };

    match template.render() {
        Ok(body) => HttpResponse::Ok().content_type("text/html").body(body),
        Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
    }
}

/// GET /applications/{id}/edit - Edit application form
pub async fn edit_form(path: web::Path<Uuid>, state: web::Data<AppState>) -> HttpResponse {
    let id = path.into_inner();

    let db_app = match state.app_repo.find_by_id(id).await {
        Ok(Some(app)) => app,
        Ok(None) => {
            return HttpResponse::NotFound().body("Application not found");
        }
        Err(e) => {
            return HttpResponse::InternalServerError().body(format!("Database error: {}", e));
        }
    };

    let application = ApplicationDetailView {
        id: db_app.id,
        name: db_app.name,
        description: db_app.description,
        compose_yaml: db_app.compose_yaml,
        status: db_app.status,
        agent_id: db_app.agent_id,
        created_at: db_app.created_at.format("%Y-%m-%d %H:%M").to_string(),
        updated_at: db_app.updated_at.format("%Y-%m-%d %H:%M").to_string(),
    };

    // Get approved agents
    let db_agents = state
        .agent_repo
        .list_by_status(AgentStatus::Approved)
        .await
        .unwrap_or_default();

    let selected_agent_id = application.agent_id;
    let agents: Vec<AgentOption> = db_agents
        .into_iter()
        .map(|a| {
            let selected = selected_agent_id == Some(a.id);
            AgentOption {
                id: a.id,
                hostname: a.hostname,
                ip_address: a.ip_address.to_string(),
                selected,
            }
        })
        .collect();

    let pending_count = state
        .agent_repo
        .count_by_status(AgentStatus::Pending)
        .await
        .unwrap_or(0) as usize;

    let template = EditApplicationTemplate {
        version: VERSION,
        active_page: "applications",
        pending_count,
        application,
        agents,
    };

    match template.render() {
        Ok(body) => HttpResponse::Ok().content_type("text/html").body(body),
        Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
    }
}

/// POST /applications/{id} - Update application
pub async fn update(
    path: web::Path<Uuid>,
    form: web::Form<UpdateAppForm>,
    state: web::Data<AppState>,
) -> HttpResponse {
    let id = path.into_inner();

    let agent_id = form
        .agent_id
        .as_ref()
        .filter(|s| !s.is_empty())
        .and_then(|s| Uuid::parse_str(s).ok());

    let update_app = UpdateApplication {
        description: form.description.clone(),
        compose_yaml: Some(form.compose_yaml.clone()),
        agent_id,
    };

    match state.app_repo.update(id, &update_app).await {
        Ok(()) => HttpResponse::SeeOther()
            .insert_header(("Location", format!("/applications/{}", id)))
            .finish(),
        Err(e) => HttpResponse::InternalServerError().body(format!("Failed to update: {}", e)),
    }
}

/// POST /applications/{id}/deploy - Deploy application (HTMX)
pub async fn deploy_htmx(path: web::Path<Uuid>, state: web::Data<AppState>) -> HttpResponse {
    let id = path.into_inner();

    // Update status to deploying
    if let Err(e) = state
        .app_repo
        .update_status(id, ApplicationStatus::Deploying)
        .await
    {
        return HttpResponse::InternalServerError().body(format!("Failed to deploy: {}", e));
    }

    // TODO: Actually send deploy command to agent

    // For now, just mark as running
    let _ = state
        .app_repo
        .update_status(id, ApplicationStatus::Running)
        .await;

    HttpResponse::Ok().body("")
}

/// POST /applications/{id}/stop - Stop application (HTMX)
pub async fn stop_htmx(path: web::Path<Uuid>, state: web::Data<AppState>) -> HttpResponse {
    let id = path.into_inner();

    // Update status to stopped
    if let Err(e) = state
        .app_repo
        .update_status(id, ApplicationStatus::Stopped)
        .await
    {
        return HttpResponse::InternalServerError().body(format!("Failed to stop: {}", e));
    }

    HttpResponse::Ok().body("")
}

/// POST /applications/{id}/start - Start application (HTMX)
pub async fn start_htmx(path: web::Path<Uuid>, state: web::Data<AppState>) -> HttpResponse {
    let id = path.into_inner();

    // Update status to running
    if let Err(e) = state
        .app_repo
        .update_status(id, ApplicationStatus::Running)
        .await
    {
        return HttpResponse::InternalServerError().body(format!("Failed to start: {}", e));
    }

    HttpResponse::Ok().body("")
}

/// DELETE /applications/{id} - Delete application (HTMX)
pub async fn delete_htmx(path: web::Path<Uuid>, state: web::Data<AppState>) -> HttpResponse {
    let id = path.into_inner();

    if let Err(e) = state.app_repo.delete(id).await {
        return HttpResponse::InternalServerError().body(format!("Failed to delete: {}", e));
    }

    HttpResponse::Ok().body("")
}

/// POST /applications/{id}/restart - Restart application (HTMX)
pub async fn restart_htmx(path: web::Path<Uuid>, state: web::Data<AppState>) -> HttpResponse {
    let id = path.into_inner();

    // First stop the application
    if let Err(e) = state
        .app_repo
        .update_status(id, ApplicationStatus::Deploying)
        .await
    {
        return HttpResponse::InternalServerError().body(format!("Failed to restart: {}", e));
    }

    // TODO: Actually send restart command to agent
    // For now, just mark as running after a brief "deploying" state
    let _ = state
        .app_repo
        .update_status(id, ApplicationStatus::Running)
        .await;

    HttpResponse::Ok().body("")
}

/// GET /applications/{id}/delete-confirm - Delete confirmation modal (HTMX)
pub async fn delete_confirm(path: web::Path<Uuid>, state: web::Data<AppState>) -> HttpResponse {
    let id = path.into_inner();

    let db_app = match state.app_repo.find_by_id(id).await {
        Ok(Some(app)) => app,
        Ok(None) => {
            return HttpResponse::NotFound().body("Application not found");
        }
        Err(e) => {
            return HttpResponse::InternalServerError().body(format!("Database error: {}", e));
        }
    };

    let application = DeleteConfirmView {
        id: db_app.id,
        name: db_app.name,
    };

    let template = DeleteConfirmTemplate { application };

    match template.render() {
        Ok(body) => HttpResponse::Ok().content_type("text/html").body(body),
        Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
    }
}

/// GET /applications/{id}/status - Get application status (HTMX polling)
pub async fn status(path: web::Path<Uuid>, state: web::Data<AppState>) -> HttpResponse {
    let id = path.into_inner();

    let db_app = match state.app_repo.find_by_id(id).await {
        Ok(Some(app)) => app,
        Ok(None) => {
            return HttpResponse::NotFound().body("Application not found");
        }
        Err(e) => {
            return HttpResponse::InternalServerError().body(format!("Database error: {}", e));
        }
    };

    let template = StatusTemplate {
        status: db_app.status.clone(),
        is_deploying: db_app.status == "deploying",
    };

    match template.render() {
        Ok(body) => HttpResponse::Ok().content_type("text/html").body(body),
        Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
    }
}

/// GET /applications/template-selector - Template selector component (HTMX)
pub async fn template_selector(_state: web::Data<AppState>) -> HttpResponse {
    // TODO: Get available templates from template cache when it's added to AppState
    // For now, return a placeholder list of common templates
    let templates = vec![
        TemplateInfo {
            name: "nginx".to_string(),
            version: "1.25".to_string(),
        },
        TemplateInfo {
            name: "postgres".to_string(),
            version: "16".to_string(),
        },
        TemplateInfo {
            name: "redis".to_string(),
            version: "7.2".to_string(),
        },
    ];

    let template = TemplateSelectorTemplate { templates };

    match template.render() {
        Ok(body) => HttpResponse::Ok().content_type("text/html").body(body),
        Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
    }
}

/// View data for delete confirmation.
#[derive(Debug, Clone)]
pub struct DeleteConfirmView {
    pub id: Uuid,
    pub name: String,
}

/// Delete confirmation modal template.
#[derive(Template)]
#[template(path = "server/applications/delete_confirm.html")]
struct DeleteConfirmTemplate {
    application: DeleteConfirmView,
}

/// Status polling template.
#[derive(Template)]
#[template(
    source = r#"
{% if status == "running" %}
<span class="status-indicator success">
    <span class="status-dot"></span>
    Running
</span>
{% else if status == "stopped" %}
<span class="status-indicator" style="background: var(--gray-200); color: var(--gray-700);">
    <span class="status-dot"></span>
    Stopped
</span>
{% else if status == "deploying" %}
<span class="status-indicator info"
      hx-get=""
      hx-trigger="every 2s"
      hx-swap="outerHTML">
    <span class="spinner" style="width: 12px; height: 12px;"></span>
    Deploying...
</span>
<div class="progress-bar" style="margin-top: 0.5rem; height: 4px; background: var(--gray-200); border-radius: 2px; overflow: hidden;">
    <div style="width: 50%; height: 100%; background: var(--primary); animation: pulse 1.5s infinite;"></div>
</div>
{% else if status == "error" %}
<span class="status-indicator danger">
    <span class="status-dot"></span>
    Error
</span>
{% else %}
<span class="status-indicator" style="background: var(--gray-200); color: var(--gray-700);">
    <span class="status-dot"></span>
    {{ status }}
</span>
{% endif %}
"#,
    ext = "html"
)]
struct StatusTemplate {
    status: String,
    #[allow(dead_code)]
    is_deploying: bool,
}

/// Template selector component template.
#[derive(Template)]
#[template(
    source = r#"
{% for template in templates %}
<div class="template-item" data-template="{{ template.name }}">
    <div class="template-info">
        <span class="template-icon">&#x1F4E6;</span>
        <div class="template-details">
            <span class="template-name">{{ template.name }}</span>
            <span class="template-version">v{{ template.version }}</span>
        </div>
    </div>
    <input type="hidden" name="templates[]" value="{{ template.name }}:{{ template.version }}">
    <button type="button" class="btn btn-outline btn-sm" onclick="removeTemplate(this)">Remove</button>
</div>
{% endfor %}
{% if templates.is_empty() %}
<div class="empty-state" style="padding: 1rem;">
    <p class="text-muted">No templates available. Add templates to the repository first.</p>
</div>
{% endif %}
"#,
    ext = "html"
)]
struct TemplateSelectorTemplate {
    templates: Vec<TemplateInfo>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_create_app_form() {
        let form = CreateAppForm {
            name: "test-app".to_string(),
            description: Some("Test description".to_string()),
            agent_id: None,
            compose_yaml: "version: '3'".to_string(),
        };

        assert_eq!(form.name, "test-app");
    }
}
