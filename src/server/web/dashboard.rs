//! Dashboard and main web UI handlers.

use actix_web::{web, HttpRequest, HttpResponse};
use askama::Template;
use std::collections::HashSet;
use uuid::Uuid;

use crate::server::state::AppState;
use crate::types::AgentStatus;

/// Version string for templates
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Agent view model for templates.
#[derive(Debug, Clone)]
pub struct AgentView {
    pub id: Uuid,
    pub hostname: String,
    pub ip_address: String,
    pub status: String,
    pub volume_base: String,
    pub last_seen: Option<String>,
    pub created_at: String,
    pub connected: bool,
}

/// Application view model for templates.
#[derive(Debug, Clone)]
pub struct AppView {
    pub id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub status: String,
    pub agent_id: Option<Uuid>,
    pub agent_name: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

/// Dashboard template context.
#[derive(Template)]
#[template(path = "server/dashboard.html")]
struct DashboardTemplate {
    version: &'static str,
    active_page: &'static str,
    pending_count: usize,
    agent_count: usize,
    app_count: usize,
    docker_connected: bool,
    uptime: String,
    recent_agents: Vec<AgentView>,
    recent_apps: Vec<AppView>,
}

/// Dashboard partial template for HTMX requests.
#[derive(Template)]
#[template(path = "server/dashboard_content.html")]
struct DashboardPartialTemplate {
    version: &'static str,
    pending_count: usize,
    agent_count: usize,
    app_count: usize,
    docker_connected: bool,
    uptime: String,
    recent_agents: Vec<AgentView>,
    recent_apps: Vec<AppView>,
}

/// Login page template context.
#[derive(Template)]
#[template(path = "server/login.html")]
struct LoginTemplate {
    version: &'static str,
    error: Option<String>,
}

/// GET / - Dashboard page
pub async fn index(req: HttpRequest, state: web::Data<AppState>) -> HttpResponse {
    // Check if this is an HTMX request
    let is_htmx = req.headers().get("HX-Request").is_some();

    // Get connected agent IDs
    let connected_ids: HashSet<String> = state
        .agents
        .read()
        .await
        .keys()
        .map(|id| id.0.clone())
        .collect();

    // Get all agents from database
    let agents = state.agent_repo.list().await.unwrap_or_default();
    let pending_count = agents
        .iter()
        .filter(|a| a.status == AgentStatus::Pending.as_str())
        .count();

    let recent_agents: Vec<AgentView> = agents
        .into_iter()
        .take(5)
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

    // Get applications from database
    let apps = state.app_repo.list().await.unwrap_or_default();
    let app_count = apps.len();

    // Get agent names for apps
    let agent_names: std::collections::HashMap<Uuid, String> = state
        .agent_repo
        .list()
        .await
        .unwrap_or_default()
        .into_iter()
        .map(|a| (a.id, a.hostname))
        .collect();

    let recent_apps: Vec<AppView> = apps
        .into_iter()
        .take(5)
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

    let agent_count = state.agent_count().await;
    let uptime_secs = state.uptime_secs();
    let uptime = format_uptime(uptime_secs);
    let docker_connected = state.docker.ping().await.is_ok();

    // Return partial template for HTMX requests, full template otherwise
    if is_htmx {
        let template = DashboardPartialTemplate {
            version: VERSION,
            pending_count,
            agent_count,
            app_count,
            docker_connected,
            uptime,
            recent_agents,
            recent_apps,
        };

        match template.render() {
            Ok(body) => HttpResponse::Ok().content_type("text/html").body(body),
            Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
        }
    } else {
        let template = DashboardTemplate {
            version: VERSION,
            active_page: "dashboard",
            pending_count,
            agent_count,
            app_count,
            docker_connected,
            uptime,
            recent_agents,
            recent_apps,
        };

        match template.render() {
            Ok(body) => HttpResponse::Ok().content_type("text/html").body(body),
            Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
        }
    }
}

/// GET /login - Login page
pub async fn login() -> HttpResponse {
    let template = LoginTemplate {
        version: VERSION,
        error: None,
    };

    match template.render() {
        Ok(body) => HttpResponse::Ok().content_type("text/html").body(body),
        Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
    }
}

/// Format uptime seconds into a human-readable string.
pub fn format_uptime(secs: u64) -> String {
    if secs < 60 {
        format!("{} seconds", secs)
    } else if secs < 3600 {
        let mins = secs / 60;
        format!("{} minute{}", mins, if mins == 1 { "" } else { "s" })
    } else if secs < 86400 {
        let hours = secs / 3600;
        let mins = (secs % 3600) / 60;
        format!(
            "{} hour{}, {} minute{}",
            hours,
            if hours == 1 { "" } else { "s" },
            mins,
            if mins == 1 { "" } else { "s" }
        )
    } else {
        let days = secs / 86400;
        let hours = (secs % 86400) / 3600;
        format!(
            "{} day{}, {} hour{}",
            days,
            if days == 1 { "" } else { "s" },
            hours,
            if hours == 1 { "" } else { "s" }
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_uptime_seconds() {
        assert_eq!(format_uptime(30), "30 seconds");
        assert_eq!(format_uptime(1), "1 seconds");
    }

    #[test]
    fn test_format_uptime_minutes() {
        assert_eq!(format_uptime(60), "1 minute");
        assert_eq!(format_uptime(120), "2 minutes");
        assert_eq!(format_uptime(90), "1 minute");
    }

    #[test]
    fn test_format_uptime_hours() {
        assert_eq!(format_uptime(3600), "1 hour, 0 minutes");
        assert_eq!(format_uptime(7200), "2 hours, 0 minutes");
        assert_eq!(format_uptime(3660), "1 hour, 1 minute");
    }

    #[test]
    fn test_format_uptime_days() {
        assert_eq!(format_uptime(86400), "1 day, 0 hours");
        assert_eq!(format_uptime(172800), "2 days, 0 hours");
        assert_eq!(format_uptime(90000), "1 day, 1 hour");
    }
}
