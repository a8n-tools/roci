//! Template management for ROCI.
//!
//! This module handles fetching and parsing image templates from Git repositories.
//! Templates define Docker Compose configurations for applications and can be
//! versioned and cached for efficient access.
//!
//! ## Nickel Templates
//!
//! Templates can be written in Nickel for advanced typing, contracts, and validation.
//! The [`NickelRenderer`] handles rendering Nickel templates with variable and secret
//! injection.

pub mod cache;
pub mod nickel;
pub mod parser;
pub mod repository;

pub use cache::TemplateCache;
pub use nickel::{validate_compose_yaml, NickelRenderer};
pub use parser::{TemplateConfig, TemplateParser, TemplateVariable};
pub use repository::{TemplateInfo, TemplateRepository};
