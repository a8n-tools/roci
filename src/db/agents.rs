//! Agent repository for database operations.

use chrono::{DateTime, Utc};
use sqlx::postgres::PgRow;
use sqlx::{FromRow, PgPool, Row};
use std::net::IpAddr;
use uuid::Uuid;

use crate::error::RociError;
use crate::types::AgentStatus;

/// Database representation of an agent.
#[derive(Debug, Clone)]
pub struct AgentRow {
    pub id: Uuid,
    pub hostname: String,
    pub ip_address: IpAddr,
    pub status: String,
    pub volume_base: String,
    pub certificate_fingerprint: Option<String>,
    pub last_seen: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl<'r> FromRow<'r, PgRow> for AgentRow {
    fn from_row(row: &'r PgRow) -> Result<Self, sqlx::Error> {
        // PostgreSQL INET type is returned as a string representation
        let ip_str: String = row.try_get("ip_address")?;
        let ip_address: IpAddr = ip_str
            .parse()
            .map_err(|e| sqlx::Error::Decode(Box::new(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("Invalid IP address: {}", e),
            ))))?;

        Ok(AgentRow {
            id: row.try_get("id")?,
            hostname: row.try_get("hostname")?,
            ip_address,
            status: row.try_get("status")?,
            volume_base: row.try_get("volume_base")?,
            certificate_fingerprint: row.try_get("certificate_fingerprint")?,
            last_seen: row.try_get("last_seen")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
        })
    }
}

/// Data for creating a new agent.
#[derive(Debug, Clone)]
pub struct CreateAgent {
    pub hostname: String,
    pub ip_address: IpAddr,
    pub volume_base: String,
    pub certificate_fingerprint: Option<String>,
}

/// Repository for agent database operations.
#[derive(Clone)]
pub struct AgentRepository {
    pool: PgPool,
}

impl AgentRepository {
    /// Create a new agent repository.
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Create a new agent in the database.
    pub async fn create(&self, agent: &CreateAgent) -> Result<AgentRow, RociError> {
        let row = sqlx::query_as::<_, AgentRow>(
            r#"
            INSERT INTO agents (hostname, ip_address, volume_base, certificate_fingerprint, status)
            VALUES ($1, $2, $3, $4, 'pending')
            RETURNING *
            "#,
        )
        .bind(&agent.hostname)
        .bind(agent.ip_address.to_string())
        .bind(&agent.volume_base)
        .bind(&agent.certificate_fingerprint)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to create agent: {}", e)))?;

        Ok(row)
    }

    /// Find an agent by ID.
    pub async fn find_by_id(&self, id: Uuid) -> Result<Option<AgentRow>, RociError> {
        let row = sqlx::query_as::<_, AgentRow>(
            r#"
            SELECT * FROM agents WHERE id = $1
            "#,
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to find agent: {}", e)))?;

        Ok(row)
    }

    /// Find an agent by hostname.
    pub async fn find_by_hostname(&self, hostname: &str) -> Result<Option<AgentRow>, RociError> {
        let row = sqlx::query_as::<_, AgentRow>(
            r#"
            SELECT * FROM agents WHERE hostname = $1
            "#,
        )
        .bind(hostname)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to find agent by hostname: {}", e)))?;

        Ok(row)
    }

    /// List all agents.
    pub async fn list(&self) -> Result<Vec<AgentRow>, RociError> {
        let rows = sqlx::query_as::<_, AgentRow>(
            r#"
            SELECT * FROM agents ORDER BY created_at DESC
            "#,
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to list agents: {}", e)))?;

        Ok(rows)
    }

    /// List agents by status.
    pub async fn list_by_status(&self, status: AgentStatus) -> Result<Vec<AgentRow>, RociError> {
        let status_str = status.as_str();
        let rows = sqlx::query_as::<_, AgentRow>(
            r#"
            SELECT * FROM agents WHERE status = $1 ORDER BY created_at DESC
            "#,
        )
        .bind(status_str)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to list agents by status: {}", e)))?;

        Ok(rows)
    }

    /// Update an agent's status.
    pub async fn update_status(&self, id: Uuid, status: AgentStatus) -> Result<(), RociError> {
        let status_str = status.as_str();
        let result = sqlx::query(
            r#"
            UPDATE agents SET status = $1 WHERE id = $2
            "#,
        )
        .bind(status_str)
        .bind(id)
        .execute(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to update agent status: {}", e)))?;

        if result.rows_affected() == 0 {
            return Err(RociError::Database("Agent not found".to_string()));
        }

        Ok(())
    }

    /// Update the last_seen timestamp for an agent.
    pub async fn update_last_seen(&self, id: Uuid) -> Result<(), RociError> {
        let result = sqlx::query(
            r#"
            UPDATE agents SET last_seen = NOW() WHERE id = $1
            "#,
        )
        .bind(id)
        .execute(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to update agent last_seen: {}", e)))?;

        if result.rows_affected() == 0 {
            return Err(RociError::Database("Agent not found".to_string()));
        }

        Ok(())
    }

    /// Delete an agent.
    pub async fn delete(&self, id: Uuid) -> Result<(), RociError> {
        let result = sqlx::query(
            r#"
            DELETE FROM agents WHERE id = $1
            "#,
        )
        .bind(id)
        .execute(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to delete agent: {}", e)))?;

        if result.rows_affected() == 0 {
            return Err(RociError::Database("Agent not found".to_string()));
        }

        Ok(())
    }

    /// Count agents by status.
    pub async fn count_by_status(&self, status: AgentStatus) -> Result<i64, RociError> {
        let status_str = status.as_str();
        let (count,): (i64,) = sqlx::query_as(
            r#"
            SELECT COUNT(*) FROM agents WHERE status = $1
            "#,
        )
        .bind(status_str)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to count agents: {}", e)))?;

        Ok(count)
    }

    /// Count all agents.
    pub async fn count_all(&self) -> Result<i64, RociError> {
        let (count,): (i64,) = sqlx::query_as(
            r#"
            SELECT COUNT(*) FROM agents
            "#,
        )
        .fetch_one(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to count agents: {}", e)))?;

        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_create_agent_struct() {
        let agent = CreateAgent {
            hostname: "test-host".to_string(),
            ip_address: "192.168.1.100".parse().unwrap(),
            volume_base: "/var/lib/roci".to_string(),
            certificate_fingerprint: None,
        };

        assert_eq!(agent.hostname, "test-host");
        assert_eq!(agent.volume_base, "/var/lib/roci");
    }
}
