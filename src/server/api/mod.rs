//! JSON API handlers for the ROCI server.
//!
//! All API endpoints return JSON responses and are mounted under `/api/v1/`.

pub mod agents;
pub mod applications;
pub mod error;
pub mod health;
pub mod policies;

use actix_web::web;

pub use health::check as health_check;

/// Configure all API routes.
///
/// This sets up all the `/api/v1/*` routes for the server.
pub fn configure(cfg: &mut web::ServiceConfig) {
    cfg.service(
        web::scope("/api/v1")
            // Health endpoints
            .route("/health", web::get().to(health::check))
            .route("/health/lite", web::get().to(health::check_lite))
            // Agent endpoints
            .service(
                web::scope("/agents")
                    .route("", web::get().to(agents::list))
                    .route("/pending", web::get().to(agents::list_pending))
                    .route("/{id}", web::get().to(agents::get))
                    .route("/{id}", web::delete().to(agents::delete))
                    .route("/{id}/approve", web::post().to(agents::approve))
                    .route("/{id}/reject", web::post().to(agents::reject)),
            )
            // Application endpoints
            .service(
                web::scope("/applications")
                    .route("", web::get().to(applications::list))
                    .route("", web::post().to(applications::create))
                    .route("/{id}", web::get().to(applications::get))
                    .route("/{id}", web::put().to(applications::update))
                    .route("/{id}", web::delete().to(applications::delete))
                    .route("/{id}/deploy", web::post().to(applications::deploy))
                    .route("/{id}/stop", web::post().to(applications::stop))
                    .route("/{id}/start", web::post().to(applications::start)),
            )
            // Policy endpoints
            .service(
                web::scope("/policies")
                    .route("", web::get().to(policies::list))
                    .route("", web::post().to(policies::create))
                    .route("/reload", web::post().to(policies::reload))
                    .route("/{id}", web::get().to(policies::get))
                    .route("/{id}", web::delete().to(policies::delete))
                    .route("/{id}/priority", web::put().to(policies::update_priority))
                    .route("/{id}/enable", web::post().to(policies::enable))
                    .route("/{id}/disable", web::post().to(policies::disable)),
            ),
    );
}
