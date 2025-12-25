//! JSON API handlers for the ROCI server.
//!
//! All API endpoints return JSON responses and are mounted under `/api/v1/`.

pub mod health;

pub use health::check as health_check;
