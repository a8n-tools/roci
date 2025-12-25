//! Policy repository for database operations.

use chrono::{DateTime, Utc};
use sqlx::postgres::PgRow;
use sqlx::{FromRow, PgPool, Row};
use uuid::Uuid;

use crate::error::RociError;
use crate::types::{ApprovalPolicy, PolicyAction, PolicyMatchType};

/// Database representation of an approval policy.
#[derive(Debug, Clone)]
pub struct PolicyRow {
    pub id: Uuid,
    pub name: String,
    pub priority: i32,
    pub match_type: String,
    pub match_config: serde_json::Value,
    pub action: String,
    pub enabled: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl<'r> FromRow<'r, PgRow> for PolicyRow {
    fn from_row(row: &'r PgRow) -> Result<Self, sqlx::Error> {
        Ok(PolicyRow {
            id: row.try_get("id")?,
            name: row.try_get("name")?,
            priority: row.try_get("priority")?,
            match_type: row.try_get("match_type")?,
            match_config: row.try_get("match_config")?,
            action: row.try_get("action")?,
            enabled: row.try_get("enabled")?,
            created_at: row.try_get("created_at")?,
            updated_at: row.try_get("updated_at")?,
        })
    }
}

impl PolicyRow {
    /// Convert a database row to an ApprovalPolicy.
    pub fn to_policy(&self) -> Result<ApprovalPolicy, RociError> {
        let match_type = self.parse_match_type()?;
        let action = PolicyAction::from_str(&self.action)
            .ok_or_else(|| RociError::Database(format!("Invalid action: {}", self.action)))?;

        Ok(ApprovalPolicy {
            id: self.id,
            name: self.name.clone(),
            priority: self.priority,
            match_type,
            action,
            enabled: self.enabled,
            created_at: self.created_at,
        })
    }

    fn parse_match_type(&self) -> Result<PolicyMatchType, RociError> {
        match self.match_type.as_str() {
            "cidr" => {
                let network = self.match_config["network"]
                    .as_str()
                    .ok_or_else(|| RociError::Database("Missing network in CIDR config".into()))?
                    .to_string();
                Ok(PolicyMatchType::Cidr { network })
            }
            "reverse_dns" => {
                let pattern = self.match_config["pattern"]
                    .as_str()
                    .ok_or_else(|| RociError::Database("Missing pattern in DNS config".into()))?
                    .to_string();
                Ok(PolicyMatchType::ReverseDns { pattern })
            }
            "totp" => Ok(PolicyMatchType::Totp),
            "time_window" => {
                let seconds = self.match_config["seconds"]
                    .as_u64()
                    .ok_or_else(|| RociError::Database("Missing seconds in time window".into()))?;
                Ok(PolicyMatchType::TimeWindow { seconds })
            }
            "any" => Ok(PolicyMatchType::Any),
            _ => Err(RociError::Database(format!(
                "Unknown match type: {}",
                self.match_type
            ))),
        }
    }
}

/// Repository for approval policy database operations.
#[derive(Clone)]
pub struct PolicyRepository {
    pool: PgPool,
}

impl PolicyRepository {
    /// Create a new policy repository.
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Create a new policy in the database.
    pub async fn create(&self, policy: &ApprovalPolicy) -> Result<ApprovalPolicy, RociError> {
        let (match_type, match_config) = Self::serialize_match_type(&policy.match_type);

        let row = sqlx::query_as::<_, PolicyRow>(
            r#"
            INSERT INTO approval_policies (id, name, priority, match_type, match_config, action, enabled)
            VALUES ($1, $2, $3, $4, $5, $6, $7)
            RETURNING *
            "#,
        )
        .bind(policy.id)
        .bind(&policy.name)
        .bind(policy.priority)
        .bind(&match_type)
        .bind(&match_config)
        .bind(policy.action.as_str())
        .bind(policy.enabled)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to create policy: {}", e)))?;

        row.to_policy()
    }

    /// Find a policy by ID.
    pub async fn find_by_id(&self, id: Uuid) -> Result<Option<ApprovalPolicy>, RociError> {
        let row = sqlx::query_as::<_, PolicyRow>(
            r#"
            SELECT * FROM approval_policies WHERE id = $1
            "#,
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to find policy: {}", e)))?;

        match row {
            Some(r) => Ok(Some(r.to_policy()?)),
            None => Ok(None),
        }
    }

    /// List all policies ordered by priority.
    pub async fn list_ordered(&self) -> Result<Vec<ApprovalPolicy>, RociError> {
        let rows = sqlx::query_as::<_, PolicyRow>(
            r#"
            SELECT * FROM approval_policies ORDER BY priority ASC, created_at ASC
            "#,
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to list policies: {}", e)))?;

        rows.into_iter().map(|r| r.to_policy()).collect()
    }

    /// List only enabled policies ordered by priority.
    pub async fn list_enabled(&self) -> Result<Vec<ApprovalPolicy>, RociError> {
        let rows = sqlx::query_as::<_, PolicyRow>(
            r#"
            SELECT * FROM approval_policies WHERE enabled = true ORDER BY priority ASC, created_at ASC
            "#,
        )
        .fetch_all(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to list enabled policies: {}", e)))?;

        rows.into_iter().map(|r| r.to_policy()).collect()
    }

    /// Update a policy's priority.
    pub async fn update_priority(&self, id: Uuid, priority: i32) -> Result<(), RociError> {
        let result = sqlx::query(
            r#"
            UPDATE approval_policies SET priority = $1, updated_at = NOW() WHERE id = $2
            "#,
        )
        .bind(priority)
        .bind(id)
        .execute(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to update policy priority: {}", e)))?;

        if result.rows_affected() == 0 {
            return Err(RociError::Database("Policy not found".to_string()));
        }

        Ok(())
    }

    /// Enable or disable a policy.
    pub async fn set_enabled(&self, id: Uuid, enabled: bool) -> Result<(), RociError> {
        let result = sqlx::query(
            r#"
            UPDATE approval_policies SET enabled = $1, updated_at = NOW() WHERE id = $2
            "#,
        )
        .bind(enabled)
        .bind(id)
        .execute(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to update policy enabled: {}", e)))?;

        if result.rows_affected() == 0 {
            return Err(RociError::Database("Policy not found".to_string()));
        }

        Ok(())
    }

    /// Delete a policy.
    pub async fn delete(&self, id: Uuid) -> Result<(), RociError> {
        let result = sqlx::query(
            r#"
            DELETE FROM approval_policies WHERE id = $1
            "#,
        )
        .bind(id)
        .execute(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to delete policy: {}", e)))?;

        if result.rows_affected() == 0 {
            return Err(RociError::Database("Policy not found".to_string()));
        }

        Ok(())
    }

    /// Count all policies.
    pub async fn count(&self) -> Result<i64, RociError> {
        let (count,): (i64,) = sqlx::query_as(
            r#"
            SELECT COUNT(*) FROM approval_policies
            "#,
        )
        .fetch_one(&self.pool)
        .await
        .map_err(|e| RociError::Database(format!("Failed to count policies: {}", e)))?;

        Ok(count)
    }

    /// Serialize a PolicyMatchType to database format.
    fn serialize_match_type(match_type: &PolicyMatchType) -> (String, serde_json::Value) {
        match match_type {
            PolicyMatchType::Cidr { network } => (
                "cidr".to_string(),
                serde_json::json!({ "network": network }),
            ),
            PolicyMatchType::ReverseDns { pattern } => (
                "reverse_dns".to_string(),
                serde_json::json!({ "pattern": pattern }),
            ),
            PolicyMatchType::Totp => ("totp".to_string(), serde_json::json!({})),
            PolicyMatchType::TimeWindow { seconds } => (
                "time_window".to_string(),
                serde_json::json!({ "seconds": seconds }),
            ),
            PolicyMatchType::Any => ("any".to_string(), serde_json::json!({})),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_serialize_match_type_cidr() {
        let match_type = PolicyMatchType::Cidr {
            network: "192.168.1.0/24".to_string(),
        };
        let (type_str, config) = PolicyRepository::serialize_match_type(&match_type);

        assert_eq!(type_str, "cidr");
        assert_eq!(config["network"], "192.168.1.0/24");
    }

    #[test]
    fn test_serialize_match_type_reverse_dns() {
        let match_type = PolicyMatchType::ReverseDns {
            pattern: "*.example.com".to_string(),
        };
        let (type_str, config) = PolicyRepository::serialize_match_type(&match_type);

        assert_eq!(type_str, "reverse_dns");
        assert_eq!(config["pattern"], "*.example.com");
    }

    #[test]
    fn test_serialize_match_type_totp() {
        let match_type = PolicyMatchType::Totp;
        let (type_str, config) = PolicyRepository::serialize_match_type(&match_type);

        assert_eq!(type_str, "totp");
        assert!(config.as_object().unwrap().is_empty());
    }

    #[test]
    fn test_serialize_match_type_time_window() {
        let match_type = PolicyMatchType::TimeWindow { seconds: 3600 };
        let (type_str, config) = PolicyRepository::serialize_match_type(&match_type);

        assert_eq!(type_str, "time_window");
        assert_eq!(config["seconds"], 3600);
    }

    #[test]
    fn test_serialize_match_type_any() {
        let match_type = PolicyMatchType::Any;
        let (type_str, config) = PolicyRepository::serialize_match_type(&match_type);

        assert_eq!(type_str, "any");
        assert!(config.as_object().unwrap().is_empty());
    }
}
