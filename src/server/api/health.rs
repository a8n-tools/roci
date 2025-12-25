//! Health check API endpoint.

use actix_web::{web, HttpResponse};
use serde::Serialize;

use crate::server::state::AppState;

/// Health check response.
#[derive(Debug, Serialize)]
pub struct HealthResponse {
    /// Current status ("ok" or "degraded")
    pub status: &'static str,
    /// Server version
    pub version: &'static str,
    /// Server uptime in seconds
    pub uptime_secs: u64,
    /// Number of connected agents
    pub agents: usize,
    /// Docker connection status
    pub docker: bool,
}

/// GET /api/v1/health
///
/// Returns the server health status.
pub async fn check(state: web::Data<AppState>) -> HttpResponse {
    // Check Docker connection
    let docker_ok = state.docker.ping().await.is_ok();

    // Get agent count
    let agent_count = state.agent_count().await;

    // Determine overall status
    let status = if docker_ok { "ok" } else { "degraded" };

    HttpResponse::Ok().json(HealthResponse {
        status,
        version: env!("CARGO_PKG_VERSION"),
        uptime_secs: state.uptime_secs(),
        agents: agent_count,
        docker: docker_ok,
    })
}

/// Lightweight health check (no Docker ping)
pub async fn check_lite() -> HttpResponse {
    #[derive(Serialize)]
    struct LiteResponse {
        status: &'static str,
        version: &'static str,
    }

    HttpResponse::Ok().json(LiteResponse {
        status: "ok",
        version: env!("CARGO_PKG_VERSION"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_health_response_serialization() {
        let response = HealthResponse {
            status: "ok",
            version: "0.1.0",
            uptime_secs: 123,
            agents: 2,
            docker: true,
        };

        let json = serde_json::to_string(&response).unwrap();
        assert!(json.contains("\"status\":\"ok\""));
        assert!(json.contains("\"docker\":true"));
    }
}
