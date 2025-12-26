//! Policy types for agent approval.
//!
//! Policies determine how agent registration requests are handled.
//! Each policy has a match type and an action to take when matched.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Types of conditions that can match an agent registration request.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum PolicyMatchType {
    /// Match by CIDR network range (e.g., "192.168.1.0/24")
    Cidr {
        /// The CIDR network range
        network: String,
    },

    /// Match by reverse DNS lookup (supports wildcards like "*.internal.corp.com")
    ReverseDns {
        /// The DNS pattern to match (wildcards supported)
        pattern: String,
    },

    /// Match if a valid TOTP code is provided
    Totp,

    /// Match if within N seconds of policy creation (time-limited approval window)
    TimeWindow {
        /// Number of seconds the window is valid
        seconds: u64,
    },

    /// Match any registration request (catch-all)
    Any,
}

impl PolicyMatchType {
    /// Get a string representation for database storage.
    pub fn type_name(&self) -> &'static str {
        match self {
            PolicyMatchType::Cidr { .. } => "cidr",
            PolicyMatchType::ReverseDns { .. } => "reverse_dns",
            PolicyMatchType::Totp => "totp",
            PolicyMatchType::TimeWindow { .. } => "time_window",
            PolicyMatchType::Any => "any",
        }
    }
}

/// Action to take when a policy matches.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PolicyAction {
    /// Automatically approve the agent
    Approve,
    /// Reject the registration request
    Reject,
    /// Hold for manual approval
    Pending,
}

impl PolicyAction {
    /// Get the string representation for database storage.
    pub fn as_str(&self) -> &'static str {
        match self {
            PolicyAction::Approve => "approve",
            PolicyAction::Reject => "reject",
            PolicyAction::Pending => "pending",
        }
    }

    /// Parse from a database string.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "approve" => Some(PolicyAction::Approve),
            "reject" => Some(PolicyAction::Reject),
            "pending" => Some(PolicyAction::Pending),
            _ => None,
        }
    }
}

/// An approval policy for agent registration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalPolicy {
    /// Unique identifier for this policy
    pub id: Uuid,
    /// Human-readable name for this policy
    pub name: String,
    /// Priority for evaluation order (lower = higher priority)
    pub priority: i32,
    /// The condition that must match for this policy to apply
    pub match_type: PolicyMatchType,
    /// The action to take when matched
    pub action: PolicyAction,
    /// Whether this policy is enabled
    pub enabled: bool,
    /// When this policy was created
    pub created_at: DateTime<Utc>,
}

impl ApprovalPolicy {
    /// Create a new policy with the given parameters.
    pub fn new(
        name: String,
        priority: i32,
        match_type: PolicyMatchType,
        action: PolicyAction,
    ) -> Self {
        Self {
            id: Uuid::new_v4(),
            name,
            priority,
            match_type,
            action,
            enabled: true,
            created_at: Utc::now(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_policy_match_type_cidr_serialization() {
        let match_type = PolicyMatchType::Cidr {
            network: "192.168.1.0/24".to_string(),
        };
        let json = serde_json::to_string(&match_type).unwrap();
        assert!(json.contains(r#""type":"cidr""#));
        assert!(json.contains(r#""network":"192.168.1.0/24""#));

        let parsed: PolicyMatchType = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, match_type);
    }

    #[test]
    fn test_policy_match_type_reverse_dns_serialization() {
        let match_type = PolicyMatchType::ReverseDns {
            pattern: "*.internal.corp.com".to_string(),
        };
        let json = serde_json::to_string(&match_type).unwrap();
        assert!(json.contains(r#""type":"reverse_dns""#));

        let parsed: PolicyMatchType = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, match_type);
    }

    #[test]
    fn test_policy_match_type_totp_serialization() {
        let match_type = PolicyMatchType::Totp;
        let json = serde_json::to_string(&match_type).unwrap();
        assert!(json.contains(r#""type":"totp""#));

        let parsed: PolicyMatchType = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, match_type);
    }

    #[test]
    fn test_policy_match_type_time_window_serialization() {
        let match_type = PolicyMatchType::TimeWindow { seconds: 3600 };
        let json = serde_json::to_string(&match_type).unwrap();
        assert!(json.contains(r#""type":"time_window""#));
        assert!(json.contains(r#""seconds":3600"#));

        let parsed: PolicyMatchType = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed, match_type);
    }

    #[test]
    fn test_policy_action_roundtrip() {
        for action in [
            PolicyAction::Approve,
            PolicyAction::Reject,
            PolicyAction::Pending,
        ] {
            let s = action.as_str();
            let parsed = PolicyAction::parse(s).unwrap();
            assert_eq!(parsed, action);
        }
    }

    #[test]
    fn test_approval_policy_new() {
        let policy = ApprovalPolicy::new(
            "Test Policy".to_string(),
            10,
            PolicyMatchType::Cidr {
                network: "10.0.0.0/8".to_string(),
            },
            PolicyAction::Approve,
        );

        assert_eq!(policy.name, "Test Policy");
        assert_eq!(policy.priority, 10);
        assert!(policy.enabled);
    }
}
