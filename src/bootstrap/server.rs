//! Bootstrap mode web server.

use actix_web::{middleware, web, App, HttpServer};
use tracing::info;

use crate::config::BootstrapConfig;
use crate::error::RociError;

use super::handlers;
use super::state::new_shared_state;

/// Run the bootstrap web wizard.
///
/// This starts a web server that guides the user through setting up the ROCI stack.
/// The wizard collects configuration (domain, admin credentials, TOTP) and then
/// deploys PostgreSQL, Infisical, and the ROCI server.
///
/// # Arguments
///
/// * `config` - Bootstrap configuration including the port to listen on
///
/// # Errors
///
/// Returns an error if the server fails to start or bind to the port.
pub async fn run_bootstrap(config: BootstrapConfig) -> Result<(), RociError> {
    let state = new_shared_state();

    info!("Starting bootstrap wizard on port {}", config.port);
    info!("Open http://localhost:{} in your browser", config.port);

    HttpServer::new(move || {
        App::new()
            .app_data(web::Data::new(state.clone()))
            .wrap(middleware::Logger::default())
            // Index
            .route("/", web::get().to(handlers::index))
            // Step 1: Domain
            .route("/step/1", web::get().to(handlers::step1))
            .route("/step/1", web::post().to(handlers::step1_submit))
            // Step 2: Admin
            .route("/step/2", web::get().to(handlers::step2))
            .route("/step/2", web::post().to(handlers::step2_submit))
            // Step 3: TOTP
            .route("/step/3", web::get().to(handlers::step3))
            .route("/step/3", web::post().to(handlers::step3_submit))
            // Step 4: Deploy
            .route("/step/4", web::get().to(handlers::step4))
            .route("/step/4", web::post().to(handlers::step4_submit))
            // Step 5: Complete
            .route("/step/5", web::get().to(handlers::step5))
            .route("/step/5", web::post().to(handlers::step5_submit))
    })
    .bind(("0.0.0.0", config.port))
    .map_err(|e| RociError::Config(format!("Failed to bind to port {}: {}", config.port, e)))?
    .run()
    .await
    .map_err(|e| RociError::Other(format!("Server error: {}", e)))?;

    Ok(())
}
