//! Middleware for the ROCI server.
//!
//! Provides authentication, logging, and other cross-cutting concerns.

pub mod auth;

pub use auth::AuthMiddleware;
