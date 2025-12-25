//! Web UI handlers for the ROCI server.
//!
//! All web handlers return HTML responses for browser-based access.

pub mod dashboard;

pub use dashboard::{index, login};
