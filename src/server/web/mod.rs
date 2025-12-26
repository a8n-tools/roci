//! Web UI handlers for the ROCI server.
//!
//! All web handlers return HTML responses for browser-based access.

pub mod agents;
pub mod applications;
pub mod containers;
pub mod dashboard;
pub mod settings;

use actix_web::web;

pub use dashboard::{index, login};

/// Configure all web routes.
///
/// This sets up all the HTML page routes for the server.
pub fn configure(cfg: &mut web::ServiceConfig) {
    cfg.service(
        web::scope("")
            // Dashboard
            .route("/", web::get().to(dashboard::index))
            .route("/login", web::get().to(dashboard::login))
            // Agents
            .route("/agents", web::get().to(agents::list))
            .route("/agents/pending", web::get().to(agents::pending))
            .route("/agents/{id}", web::get().to(agents::detail))
            .route("/agents/{id}/approve", web::post().to(agents::approve_htmx))
            .route("/agents/{id}/reject", web::post().to(agents::reject_htmx))
            .route("/agents/{id}", web::delete().to(agents::delete_htmx))
            // Applications
            .route("/applications", web::get().to(applications::list))
            .route("/applications/new", web::get().to(applications::new_form))
            .route(
                "/applications/template-selector",
                web::get().to(applications::template_selector),
            )
            .route("/applications", web::post().to(applications::create))
            .route("/applications/{id}", web::get().to(applications::detail))
            .route(
                "/applications/{id}/edit",
                web::get().to(applications::edit_form),
            )
            .route("/applications/{id}", web::post().to(applications::update))
            .route(
                "/applications/{id}/deploy",
                web::post().to(applications::deploy_htmx),
            )
            .route(
                "/applications/{id}/stop",
                web::post().to(applications::stop_htmx),
            )
            .route(
                "/applications/{id}/start",
                web::post().to(applications::start_htmx),
            )
            .route(
                "/applications/{id}/restart",
                web::post().to(applications::restart_htmx),
            )
            .route(
                "/applications/{id}/status",
                web::get().to(applications::status),
            )
            .route(
                "/applications/{id}/delete-confirm",
                web::get().to(applications::delete_confirm),
            )
            .route(
                "/applications/{id}",
                web::delete().to(applications::delete_htmx),
            )
            // Containers
            .route("/containers", web::get().to(containers::list))
            .route("/containers/import", web::get().to(containers::import_form))
            .route(
                "/containers/import",
                web::post().to(containers::import_submit),
            )
            // Settings
            .route("/settings", web::get().to(settings::index))
            .route("/settings/policies", web::get().to(settings::policies)),
    );
}
