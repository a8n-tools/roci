//! Infisical integration for secrets and configuration management.
//!
//! This module provides integration with [Infisical](https://infisical.com/) for:
//! - Secrets storage and retrieval
//! - User authentication validation
//! - Application definition storage
//!
//! ## Authentication
//!
//! ROCI uses Infisical's Universal Auth (machine identities) to authenticate
//! with the Infisical API. You need a Client ID and Client Secret from an
//! Infisical machine identity.
//!
//! ## Usage
//!
//! ```rust,ignore
//! use roci::infisical::InfisicalClient;
//!
//! let mut client = InfisicalClient::new(
//!     "https://app.infisical.com",
//!     "your-client-id",
//!     "your-client-secret",
//! ).await?;
//!
//! // Get secrets for a project
//! let secrets = client.get_secrets("project-id", "production").await?;
//! ```

pub mod auth;
pub mod client;
pub mod secrets;

pub use auth::UserInfo;
pub use client::InfisicalClient;
pub use secrets::{ApplicationDefinition, Secret};
