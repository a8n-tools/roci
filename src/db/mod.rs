//! Database operations for ROCI.
//!
//! This module provides database connectivity, migrations, and repository
//! implementations for all database entities.

pub mod agents;
pub mod applications;
pub mod policies;
pub mod sessions;

use sqlx::postgres::{PgPool, PgPoolOptions};
use tracing::info;

use crate::error::RociError;

pub use agents::{AgentRepository, CreateAgent};
pub use applications::{ApplicationRepository, ApplicationStatus, CreateApplication};
pub use policies::PolicyRepository;
pub use sessions::SessionRepository;

/// Default maximum number of database connections.
const DEFAULT_MAX_CONNECTIONS: u32 = 10;

/// Connect to the PostgreSQL database.
///
/// # Arguments
///
/// * `database_url` - PostgreSQL connection string
///
/// # Errors
///
/// Returns an error if the connection fails.
pub async fn connect(database_url: &str) -> Result<PgPool, RociError> {
    info!("Connecting to database...");

    let pool = PgPoolOptions::new()
        .max_connections(DEFAULT_MAX_CONNECTIONS)
        .connect(database_url)
        .await
        .map_err(|e| RociError::Database(format!("Failed to connect to database: {}", e)))?;

    info!("Database connection established");
    Ok(pool)
}

/// Connect to the database with custom pool options.
///
/// # Arguments
///
/// * `database_url` - PostgreSQL connection string
/// * `max_connections` - Maximum number of connections in the pool
pub async fn connect_with_options(
    database_url: &str,
    max_connections: u32,
) -> Result<PgPool, RociError> {
    info!(
        "Connecting to database with {} max connections...",
        max_connections
    );

    let pool = PgPoolOptions::new()
        .max_connections(max_connections)
        .connect(database_url)
        .await
        .map_err(|e| RociError::Database(format!("Failed to connect to database: {}", e)))?;

    info!("Database connection established");
    Ok(pool)
}

/// Run database migrations.
///
/// This applies any pending migrations from the `migrations/` directory.
///
/// # Arguments
///
/// * `pool` - Database connection pool
///
/// # Errors
///
/// Returns an error if migrations fail.
pub async fn run_migrations(pool: &PgPool) -> Result<(), RociError> {
    info!("Running database migrations...");

    sqlx::migrate!("./migrations")
        .run(pool)
        .await
        .map_err(|e| RociError::Database(format!("Migration failed: {}", e)))?;

    info!("Database migrations completed");
    Ok(())
}

/// Check if the database is healthy.
///
/// Performs a simple query to verify connectivity.
pub async fn health_check(pool: &PgPool) -> Result<bool, RociError> {
    let result: (i32,) = sqlx::query_as("SELECT 1")
        .fetch_one(pool)
        .await
        .map_err(|e| RociError::Database(format!("Health check failed: {}", e)))?;

    Ok(result.0 == 1)
}

#[cfg(test)]
mod tests {
    #[test]
    fn test_default_max_connections() {
        assert_eq!(super::DEFAULT_MAX_CONNECTIONS, 10);
    }
}
