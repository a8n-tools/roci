//! Session repository for database operations.

use chrono::{DateTime, Duration, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::error::RociError;

/// Database representation of a session.
#[derive(Debug, Clone, sqlx::FromRow)]
pub struct SessionRow {
    pub id: Uuid,
    pub user_id: String,
    pub token_hash: String,
    pub expires_at: DateTime<Utc>,
    pub created_at: DateTime<Utc>,
}

/// Data for creating a new session.
#[derive(Debug, Clone)]
pub struct CreateSession {
    pub user_id: String,
    pub token_hash: String,
    pub expires_in: Duration,
}

/// Repository for session database operations.
#[derive(Clone)]
pub struct SessionRepository {
    pool: PgPool,
}

impl SessionRepository {
    /// Create a new session repository.
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Create a new session.
    pub async fn create(&self, session: &CreateSession) -> Result<SessionRow, RociError> {
        let expires_at = Utc::now() + session.expires_in;

        let row = sqlx::query_as::<_, SessionRow>(
            r#"
            INSERT INTO sessions (user_id, token_hash, expires_at)
            VALUES ($1, $2, $3)
            RETURNING *
            "#,
        )
        .bind(&session.user_id)
        .bind(&session.token_hash)
        .bind(expires_at)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to create session: {}", e)))?;

        Ok(row)
    }

    /// Find a session by ID.
    pub async fn find_by_id(&self, id: Uuid) -> Result<Option<SessionRow>, RociError> {
        let row = sqlx::query_as::<_, SessionRow>(
            r#"
            SELECT * FROM sessions WHERE id = $1 AND expires_at > NOW()
            "#,
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to find session: {}", e)))?;

        Ok(row)
    }

    /// Find a session by token hash.
    pub async fn find_by_token(&self, token_hash: &str) -> Result<Option<SessionRow>, RociError> {
        let row = sqlx::query_as::<_, SessionRow>(
            r#"
            SELECT * FROM sessions WHERE token_hash = $1 AND expires_at > NOW()
            "#,
        )
        .bind(token_hash)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to find session by token: {}", e)))?;

        Ok(row)
    }

    /// Delete a session (logout).
    pub async fn delete(&self, id: Uuid) -> Result<(), RociError> {
        sqlx::query(
            r#"
            DELETE FROM sessions WHERE id = $1
            "#,
        )
        .bind(id)
        .execute(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to delete session: {}", e)))?;

        Ok(())
    }

    /// Delete all sessions for a user.
    pub async fn delete_all_for_user(&self, user_id: &str) -> Result<u64, RociError> {
        let result = sqlx::query(
            r#"
            DELETE FROM sessions WHERE user_id = $1
            "#,
        )
        .bind(user_id)
        .execute(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to delete user sessions: {}", e)))?;

        Ok(result.rows_affected())
    }

    /// Delete expired sessions (cleanup).
    pub async fn delete_expired(&self) -> Result<u64, RociError> {
        let result = sqlx::query(
            r#"
            DELETE FROM sessions WHERE expires_at < NOW()
            "#,
        )
        .execute(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to delete expired sessions: {}", e)))?;

        Ok(result.rows_affected())
    }

    /// Extend a session's expiration.
    pub async fn extend(&self, id: Uuid, extend_by: Duration) -> Result<(), RociError> {
        let result = sqlx::query(
            r#"
            UPDATE sessions SET expires_at = expires_at + $1 WHERE id = $2 AND expires_at > NOW()
            "#,
        )
        .bind(extend_by)
        .bind(id)
        .execute(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to extend session: {}", e)))?;

        if result.rows_affected() == 0 {
            return Err(RociError::Database(
                "Session not found or expired".to_string(),
            ));
        }

        Ok(())
    }

    /// Count active sessions for a user.
    pub async fn count_for_user(&self, user_id: &str) -> Result<i64, RociError> {
        let (count,): (i64,) = sqlx::query_as(
            r#"
            SELECT COUNT(*) FROM sessions WHERE user_id = $1 AND expires_at > NOW()
            "#,
        )
        .bind(user_id)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to count sessions: {}", e)))?;

        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_create_session_struct() {
        let session = CreateSession {
            user_id: "admin".to_string(),
            token_hash: "abc123".to_string(),
            expires_in: Duration::hours(24),
        };

        assert_eq!(session.user_id, "admin");
    }
}
