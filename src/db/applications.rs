//! Application repository for database operations.

use chrono::{DateTime, Utc};
use sqlx::postgres::PgRow;
use sqlx::{FromRow, PgPool, Row};
use uuid::Uuid;

use crate::error::RociError;

/// Application status in the system.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplicationStatus {
    Stopped,
    Running,
    Deploying,
    Error,
}

impl ApplicationStatus {
    /// Get the string representation for database storage.
    pub fn as_str(&self) -> &'static str {
        match self {
            ApplicationStatus::Stopped => "stopped",
            ApplicationStatus::Running => "running",
            ApplicationStatus::Deploying => "deploying",
            ApplicationStatus::Error => "error",
        }
    }

    /// Parse from a database string.
    pub fn from_str(s: &str) -> Option<Self> {
        match s {
            "stopped" => Some(ApplicationStatus::Stopped),
            "running" => Some(ApplicationStatus::Running),
            "deploying" => Some(ApplicationStatus::Deploying),
            "error" => Some(ApplicationStatus::Error),
            _ => None,
        }
    }
}

/// Database representation of an application.
#[derive(Debug, Clone)]
pub struct ApplicationRow {
    pub id: Uuid,
    pub name: String,
    pub description: Option<String>,
    pub compose_yaml: String,
    pub status: String,
    pub agent_id: Option<Uuid>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl<'r> FromRow<'r, PgRow> for ApplicationRow {
    fn from_row(row: &'r PgRow) -> Result<Self, sqlx::Error> {
        Ok(ApplicationRow {
            id: row.try_get("id")?,
            name: row.try_get("name")?,
            description: row.try_get("description")?,
            compose_yaml: row.try_get("compose_yaml")?,
            status: row.try_get("status")?,
            agent_id: row.try_get("agent_id")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
        })
    }
}

/// Data for creating a new application.
#[derive(Debug, Clone)]
pub struct CreateApplication {
    pub name: String,
    pub description: Option<String>,
    pub compose_yaml: String,
    pub agent_id: Option<Uuid>,
}

/// Data for updating an application.
#[derive(Debug, Clone)]
pub struct UpdateApplication {
    pub description: Option<String>,
    pub compose_yaml: Option<String>,
    pub agent_id: Option<Uuid>,
}

/// Repository for application database operations.
#[derive(Clone)]
pub struct ApplicationRepository {
    pool: PgPool,
}

impl ApplicationRepository {
    /// Create a new application repository.
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Create a new application in the database.
    pub async fn create(&self, app: &CreateApplication) -> Result<ApplicationRow, RociError> {
        let row = sqlx::query_as::<_, ApplicationRow>(
            r#"
            INSERT INTO applications (name, description, compose_yaml, agent_id)
            VALUES ($1, $2, $3, $4)
            RETURNING *
            "#,
        )
        .bind(&app.name)
        .bind(&app.description)
        .bind(&app.compose_yaml)
        .bind(app.agent_id)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to create application: {}", e)))?;

        Ok(row)
    }

    /// Find an application by ID.
    pub async fn find_by_id(&self, id: Uuid) -> Result<Option<ApplicationRow>, RociError> {
        let row = sqlx::query_as::<_, ApplicationRow>(
            r#"
            SELECT * FROM applications WHERE id = $1
            "#,
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to find application: {}", e)))?;

        Ok(row)
    }

    /// Find an application by name.
    pub async fn find_by_name(&self, name: &str) -> Result<Option<ApplicationRow>, RociError> {
        let row = sqlx::query_as::<_, ApplicationRow>(
            r#"
            SELECT * FROM applications WHERE name = $1
            "#,
        )
        .bind(name)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to find application by name: {}", e)))?;

        Ok(row)
    }

    /// List all applications.
    pub async fn list(&self) -> Result<Vec<ApplicationRow>, RociError> {
        let rows = sqlx::query_as::<_, ApplicationRow>(
            r#"
            SELECT * FROM applications ORDER BY name ASC
            "#,
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to list applications: {}", e)))?;

        Ok(rows)
    }

    /// List applications by agent.
    pub async fn list_by_agent(&self, agent_id: Uuid) -> Result<Vec<ApplicationRow>, RociError> {
        let rows = sqlx::query_as::<_, ApplicationRow>(
            r#"
            SELECT * FROM applications WHERE agent_id = $1 ORDER BY name ASC
            "#,
        )
        .bind(agent_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to list applications by agent: {}", e)))?;

        Ok(rows)
    }

    /// List applications by status.
    pub async fn list_by_status(
        &self,
        status: ApplicationStatus,
    ) -> Result<Vec<ApplicationRow>, RociError> {
        let rows = sqlx::query_as::<_, ApplicationRow>(
            r#"
            SELECT * FROM applications WHERE status = $1 ORDER BY name ASC
            "#,
        )
        .bind(status.as_str())
        .fetch_all(&self.pool)
        .await
        .map_err(|e| {
            RociError::Database(format!("Failed to list applications by status: {}", e))
        })?;

        Ok(rows)
    }

    /// Update an application's status.
    pub async fn update_status(
        &self,
        id: Uuid,
        status: ApplicationStatus,
    ) -> Result<(), RociError> {
        let result = sqlx::query(
            r#"
            UPDATE applications SET status = $1, updated_at = NOW() WHERE id = $2
            "#,
        )
        .bind(status.as_str())
        .bind(id)
        .execute(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to update application status: {}", e)))?;

        if result.rows_affected() == 0 {
            return Err(RociError::Database("Application not found".to_string()));
        }

        Ok(())
    }

    /// Update an application.
    pub async fn update(&self, id: Uuid, update: &UpdateApplication) -> Result<(), RociError> {
        // Build dynamic update query based on which fields are provided
        let mut query = String::from("UPDATE applications SET updated_at = NOW()");
        let mut param_idx = 1;

        if update.description.is_some() {
            query.push_str(&format!(", description = ${}", param_idx));
            param_idx += 1;
        }
        if update.compose_yaml.is_some() {
            query.push_str(&format!(", compose_yaml = ${}", param_idx));
            param_idx += 1;
        }
        if update.agent_id.is_some() {
            query.push_str(&format!(", agent_id = ${}", param_idx));
            param_idx += 1;
        }

        query.push_str(&format!(" WHERE id = ${}", param_idx));

        let mut query_builder = sqlx::query(&query);

        if let Some(ref desc) = update.description {
            query_builder = query_builder.bind(desc);
        }
        if let Some(ref yaml) = update.compose_yaml {
            query_builder = query_builder.bind(yaml);
        }
        if let Some(agent_id) = update.agent_id {
            query_builder = query_builder.bind(agent_id);
        }

        query_builder = query_builder.bind(id);

        let result = query_builder
            .execute(&self.pool)
            .await
            .map_err(|e| RociError::Database(format!("Failed to update application: {}", e)))?;

        if result.rows_affected() == 0 {
            return Err(RociError::Database("Application not found".to_string()));
        }

        Ok(())
    }

    /// Assign an application to an agent.
    pub async fn assign_agent(&self, id: Uuid, agent_id: Option<Uuid>) -> Result<(), RociError> {
        let result = sqlx::query(
            r#"
            UPDATE applications SET agent_id = $1, updated_at = NOW() WHERE id = $2
            "#,
        )
        .bind(agent_id)
        .bind(id)
        .execute(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to assign agent: {}", e)))?;

        if result.rows_affected() == 0 {
            return Err(RociError::Database("Application not found".to_string()));
        }

        Ok(())
    }

    /// Delete an application.
    pub async fn delete(&self, id: Uuid) -> Result<(), RociError> {
        let result = sqlx::query(
            r#"
            DELETE FROM applications WHERE id = $1
            "#,
        )
        .bind(id)
        .execute(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to delete application: {}", e)))?;

        if result.rows_affected() == 0 {
            return Err(RociError::Database("Application not found".to_string()));
        }

        Ok(())
    }

    /// Count all applications.
    pub async fn count(&self) -> Result<i64, RociError> {
        let (count,): (i64,) = sqlx::query_as(
            r#"
            SELECT COUNT(*) FROM applications
            "#,
        )
        .fetch_one(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to count applications: {}", e)))?;

        Ok(count)
    }

    /// Count applications by status.
    pub async fn count_by_status(&self, status: ApplicationStatus) -> Result<i64, RociError> {
        let (count,): (i64,) = sqlx::query_as(
            r#"
            SELECT COUNT(*) FROM applications WHERE status = $1
            "#,
        )
        .bind(status.as_str())
        .fetch_one(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to count applications: {}", e)))?;

        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_application_status_roundtrip() {
        for status in [
            ApplicationStatus::Stopped,
            ApplicationStatus::Running,
            ApplicationStatus::Deploying,
            ApplicationStatus::Error,
        ] {
            let s = status.as_str();
            let parsed = ApplicationStatus::from_str(s).unwrap();
            assert_eq!(parsed, status);
        }
    }

    #[test]
    fn test_create_application_struct() {
        let app = CreateApplication {
            name: "test-app".to_string(),
            description: Some("Test application".to_string()),
            compose_yaml: "version: '3'\nservices: {}".to_string(),
            agent_id: None,
        };

        assert_eq!(app.name, "test-app");
    }
}
