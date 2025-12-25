//! ROCI server main entry point.

use actix_web::{middleware, web, App, HttpServer};
use tracing::info;

use crate::config::ServerConfig;
use crate::error::RociError;

use super::api;
use super::state::AppState;
use super::web as web_handlers;
use super::ws;

/// Run the ROCI server.
///
/// This starts the main server with both API and Web UI endpoints.
///
/// # Arguments
///
/// * `config` - Server configuration including port
///
/// # Errors
///
/// Returns an error if the server fails to start or bind to the port.
pub async fn run_server(config: ServerConfig) -> Result<(), RociError> {
    info!("Initializing ROCI server...");

    // Initialize application state with database connection
    let state = match AppState::new(&config.database_url).await {
        Ok(state) => {
            info!("Connected to Docker and database");
            web::Data::new(state)
        }
        Err(e) => {
            return Err(RociError::Other(format!(
                "Failed to initialize server state: {}",
                e
            )));
        }
    };

    info!("Starting ROCI server on port {}", config.port);
    info!("API available at http://localhost:{}/api/v1/", config.port);
    info!("Web UI available at http://localhost:{}/", config.port);
    info!("WebSocket endpoint at ws://localhost:{}/ws/agent", config.port);

    HttpServer::new(move || {
        App::new()
            .app_data(state.clone())
            // Logging middleware
            .wrap(middleware::Logger::default())
            // Compress responses
            .wrap(middleware::Compress::default())
            // WebSocket route for agent connections
            .route("/ws/agent", web::get().to(ws::agent_ws))
            // API routes - JSON responses
            .service(
                web::scope("/api/v1")
                    .route("/health", web::get().to(api::health_check))
                    .route("/health/lite", web::get().to(api::health::check_lite)),
            )
            // Web routes - HTML responses
            .service(
                web::scope("")
                    .route("/", web::get().to(web_handlers::index))
                    .route("/login", web::get().to(web_handlers::login)),
            )
    })
    .bind(("0.0.0.0", config.port))
    .map_err(|e| RociError::Config(format!("Failed to bind to port {}: {}", config.port, e)))?
    .run()
    .await
    .map_err(|e| RociError::Other(format!("Server error: {}", e)))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_server_config() {
        let config = ServerConfig::default();
        assert_eq!(config.port, 8080);
        assert!(config.database_url.contains("postgres://"));
    }
}
