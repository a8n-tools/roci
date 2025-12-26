//! Error types for ROCI.
//!
//! This module defines the error types used throughout ROCI.
//! All errors are wrapped in [`RociError`] which provides context
//! about what went wrong.
//!
//! ## Usage
//!
//! ```rust,ignore
//! use roci::{Result, RociError};
//!
//! fn validate_path(path: &str) -> Result<()> {
//!     if path.contains("..") {
//!         return Err(RociError::PathDenied(path.to_string()));
//!     }
//!     Ok(())
//! }
//! ```

use thiserror::Error;

/// Error types for the ROCI application.
#[derive(Error, Debug)]
pub enum RociError {
    /// Configuration-related errors
    #[error("Configuration error: {0}")]
    Config(String),

    /// IO errors
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    /// Path is not under the allowed base directory
    #[error("Path '{path}' is not under allowed base '{base}'")]
    PathNotAllowed {
        /// The path that was rejected
        path: String,
        /// The allowed base path
        base: String,
    },

    /// Path is in the system deny list
    #[error("Path '{0}' is in the system deny list")]
    PathDenied(String),

    /// Path contains a symlink that escapes the allowed base
    #[error("Path '{0}' contains a symlink that escapes the allowed base")]
    SymlinkEscape(String),

    /// Docker API errors
    #[error("Docker error: {0}")]
    Docker(String),

    /// Container not found
    #[error("Container not found: {0}")]
    ContainerNotFound(String),

    /// Docker compose command failed
    #[error("Docker compose command failed: {stderr}")]
    ComposeError {
        /// Standard output from the command
        stdout: String,
        /// Standard error from the command
        stderr: String,
    },

    /// Docker compose is not available
    #[error("Docker compose is not available")]
    ComposeNotFound,

    /// Database errors
    #[error("Database error: {0}")]
    Database(String),

    /// Connection errors
    #[error("Connection error: {0}")]
    Connection(String),

    /// Registration rejected by server
    #[error("Registration rejected: {0}")]
    RegistrationRejected(String),

    /// Unexpected message received
    #[error("Unexpected message received")]
    UnexpectedMessage,

    /// Certificate/TLS errors
    #[error("Certificate error: {0}")]
    Certificate(String),

    /// Template errors
    #[error("Template error: {0}")]
    Template(String),

    /// Validation errors
    #[error("Validation error: {0}")]
    Validation(String),

    /// General errors
    #[error("{0}")]
    Other(String),
}

/// Result type alias using RociError
pub type Result<T> = std::result::Result<T, RociError>;
