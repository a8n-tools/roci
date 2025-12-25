//! Dashboard and main web UI handlers.

use actix_web::{web, HttpResponse};
use askama::Template;

use crate::server::state::AppState;

/// Version string for templates
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Dashboard template context.
#[derive(Template)]
#[template(path = "server/dashboard.html")]
struct DashboardTemplate {
    version: &'static str,
    agent_count: usize,
    uptime: String,
    docker_status: &'static str,
}

/// Login page template context.
#[derive(Template)]
#[template(path = "server/login.html")]
struct LoginTemplate {
    version: &'static str,
    error: Option<String>,
}

/// GET / - Dashboard page
pub async fn index(state: web::Data<AppState>) -> HttpResponse {
    let agent_count = state.agent_count().await;
    let uptime_secs = state.uptime_secs();

    // Format uptime nicely
    let uptime = format_uptime(uptime_secs);

    // Check Docker status
    let docker_status = if state.docker.ping().await.is_ok() {
        "Connected"
    } else {
        "Disconnected"
    };

    let template = DashboardTemplate {
        version: VERSION,
        agent_count,
        uptime,
        docker_status,
    };

    match template.render() {
        Ok(body) => HttpResponse::Ok().content_type("text/html").body(body),
        Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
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
fn format_uptime(secs: u64) -> String {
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
