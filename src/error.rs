use thiserror::Error;

/// Error types for the ROCI application
#[derive(Error, Debug)]
pub enum RociError {
    /// Configuration-related errors
    #[error("Configuration error: {0}")]
    Config(String),

    /// IO errors
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    /// General errors
    #[error("{0}")]
    Other(String),
}

/// Result type alias using RociError
pub type Result<T> = std::result::Result<T, RociError>;
