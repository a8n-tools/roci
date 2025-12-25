//! Template management for ROCI.
//!
//! This module handles fetching and parsing image templates from Git repositories.
//! Templates define Docker Compose configurations for applications and can be
//! versioned and cached for efficient access.

pub mod cache;
pub mod parser;
pub mod repository;

pub use cache::TemplateCache;
pub use parser::{TemplateConfig, TemplateParser, TemplateVariable};
pub use repository::{TemplateInfo, TemplateRepository};
