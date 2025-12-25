//! Policy evaluation for agent registration.
//!
//! The evaluator checks registration requests against configured policies
//! and determines the appropriate action (approve, reject, or pending).

use std::net::IpAddr;
use std::sync::Arc;

use chrono::Utc;
use tokio::sync::RwLock;
use tracing::{debug, info};

use crate::types::{ApprovalPolicy, PolicyAction, PolicyMatchType};

use super::matcher::{matches_cidr, matches_reverse_dns, validate_totp};

/// Context for evaluating a registration request.
#[derive(Debug, Clone)]
pub struct RegistrationContext {
    /// The hostname provided by the agent
    pub hostname: String,
    /// The IP address the agent is connecting from
    pub ip_address: IpAddr,
    /// The TOTP code provided (if any)
    pub totp_code: Option<String>,
}

/// Evaluates agent registration requests against configured policies.
pub struct PolicyEvaluator {
    /// The ordered list of policies (by priority)
    policies: Arc<RwLock<Vec<ApprovalPolicy>>>,
    /// The TOTP secret for validation (if configured)
    totp_secret: Option<String>,
}

impl PolicyEvaluator {
    /// Create a new policy evaluator.
    pub fn new(totp_secret: Option<String>) -> Self {
        Self {
            policies: Arc::new(RwLock::new(Vec::new())),
            totp_secret,
        }
    }

    /// Create a policy evaluator with initial policies.
    pub fn with_policies(policies: Vec<ApprovalPolicy>, totp_secret: Option<String>) -> Self {
        // Sort by priority (lower = higher priority)
        let mut sorted = policies;
        sorted.sort_by_key(|p| p.priority);

        Self {
            policies: Arc::new(RwLock::new(sorted)),
            totp_secret,
        }
    }

    /// Update the policies.
    ///
    /// Policies will be sorted by priority automatically.
    pub async fn set_policies(&self, policies: Vec<ApprovalPolicy>) {
        let mut sorted = policies;
        sorted.sort_by_key(|p| p.priority);

        let mut guard = self.policies.write().await;
        *guard = sorted;
    }

    /// Add a policy to the evaluator.
    pub async fn add_policy(&self, policy: ApprovalPolicy) {
        let mut guard = self.policies.write().await;
        guard.push(policy);
        guard.sort_by_key(|p| p.priority);
    }

    /// Remove a policy by ID.
    pub async fn remove_policy(&self, id: &uuid::Uuid) -> bool {
        let mut guard = self.policies.write().await;
        let initial_len = guard.len();
        guard.retain(|p| &p.id != id);
        guard.len() < initial_len
    }

    /// Get the current policies.
    pub async fn get_policies(&self) -> Vec<ApprovalPolicy> {
        self.policies.read().await.clone()
    }

    /// Evaluate a registration request against all policies.
    ///
    /// Returns the action from the first matching policy, or `PolicyAction::Pending`
    /// if no policies match.
    pub async fn evaluate(&self, context: &RegistrationContext) -> PolicyAction {
        let policies = self.policies.read().await;

        info!(
            "Evaluating registration from {} ({}) against {} policies",
            context.hostname,
            context.ip_address,
            policies.len()
        );

        for policy in policies.iter() {
            // Skip disabled policies
            if !policy.enabled {
                debug!("Skipping disabled policy: {}", policy.name);
                continue;
            }

            debug!(
                "Checking policy '{}' (priority {})",
                policy.name, policy.priority
            );

            if self.matches_policy(policy, context).await {
                info!(
                    "Policy '{}' matched, action: {:?}",
                    policy.name, policy.action
                );
                return policy.action;
            }
        }

        info!("No policy matched, defaulting to Pending");
        PolicyAction::Pending
    }

    /// Check if a registration context matches a policy's conditions.
    async fn matches_policy(&self, policy: &ApprovalPolicy, context: &RegistrationContext) -> bool {
        match &policy.match_type {
            PolicyMatchType::Cidr { network } => {
                matches_cidr(context.ip_address, network)
            }

            PolicyMatchType::ReverseDns { pattern } => {
                matches_reverse_dns(context.ip_address, pattern).await
            }

            PolicyMatchType::Totp => {
                if let (Some(ref secret), Some(ref code)) = (&self.totp_secret, &context.totp_code) {
                    validate_totp(secret, code)
                } else {
                    debug!("TOTP policy: no secret configured or no code provided");
                    false
                }
            }

            PolicyMatchType::TimeWindow { seconds } => {
                let now = Utc::now();
                let policy_age = now.signed_duration_since(policy.created_at);
                let within_window = policy_age.num_seconds() >= 0
                    && policy_age.num_seconds() < *seconds as i64;
                debug!(
                    "Time window check: policy age = {}s, window = {}s, within = {}",
                    policy_age.num_seconds(),
                    seconds,
                    within_window
                );
                within_window
            }

            PolicyMatchType::Any => {
                debug!("Any policy always matches");
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;
    use uuid::Uuid;

    fn create_test_context() -> RegistrationContext {
        RegistrationContext {
            hostname: "docker-host-1".to_string(),
            ip_address: IpAddr::from_str("192.168.1.100").unwrap(),
            totp_code: None,
        }
    }

    #[tokio::test]
    async fn test_evaluate_no_policies_returns_pending() {
        let evaluator = PolicyEvaluator::new(None);
        let context = create_test_context();

        let action = evaluator.evaluate(&context).await;
        assert_eq!(action, PolicyAction::Pending);
    }

    #[tokio::test]
    async fn test_evaluate_cidr_match_approve() {
        let policy = ApprovalPolicy::new(
            "Allow local network".to_string(),
            10,
            PolicyMatchType::Cidr {
                network: "192.168.1.0/24".to_string(),
            },
            PolicyAction::Approve,
        );

        let evaluator = PolicyEvaluator::with_policies(vec![policy], None);
        let context = create_test_context();

        let action = evaluator.evaluate(&context).await;
        assert_eq!(action, PolicyAction::Approve);
    }

    #[tokio::test]
    async fn test_evaluate_cidr_no_match() {
        let policy = ApprovalPolicy::new(
            "Allow different network".to_string(),
            10,
            PolicyMatchType::Cidr {
                network: "10.0.0.0/8".to_string(),
            },
            PolicyAction::Approve,
        );

        let evaluator = PolicyEvaluator::with_policies(vec![policy], None);
        let context = create_test_context();

        let action = evaluator.evaluate(&context).await;
        assert_eq!(action, PolicyAction::Pending);
    }

    #[tokio::test]
    async fn test_evaluate_priority_order() {
        // High priority reject policy
        let reject_policy = ApprovalPolicy {
            id: Uuid::new_v4(),
            name: "Reject all".to_string(),
            priority: 1, // Higher priority (lower number)
            match_type: PolicyMatchType::Any,
            action: PolicyAction::Reject,
            enabled: true,
            created_at: Utc::now(),
        };

        // Lower priority approve policy
        let approve_policy = ApprovalPolicy {
            id: Uuid::new_v4(),
            name: "Approve all".to_string(),
            priority: 10, // Lower priority
            match_type: PolicyMatchType::Any,
            action: PolicyAction::Approve,
            enabled: true,
            created_at: Utc::now(),
        };

        // Add in wrong order - should still evaluate by priority
        let evaluator = PolicyEvaluator::with_policies(
            vec![approve_policy, reject_policy],
            None,
        );
        let context = create_test_context();

        // Should match the reject policy first (priority 1)
        let action = evaluator.evaluate(&context).await;
        assert_eq!(action, PolicyAction::Reject);
    }

    #[tokio::test]
    async fn test_evaluate_disabled_policy_skipped() {
        let mut policy = ApprovalPolicy::new(
            "Disabled approve".to_string(),
            1,
            PolicyMatchType::Any,
            PolicyAction::Approve,
        );
        policy.enabled = false;

        let evaluator = PolicyEvaluator::with_policies(vec![policy], None);
        let context = create_test_context();

        // Should fall through to default pending
        let action = evaluator.evaluate(&context).await;
        assert_eq!(action, PolicyAction::Pending);
    }

    #[tokio::test]
    async fn test_evaluate_time_window_within() {
        let policy = ApprovalPolicy {
            id: Uuid::new_v4(),
            name: "Time window".to_string(),
            priority: 1,
            match_type: PolicyMatchType::TimeWindow { seconds: 3600 },
            action: PolicyAction::Approve,
            enabled: true,
            created_at: Utc::now(), // Just created
        };

        let evaluator = PolicyEvaluator::with_policies(vec![policy], None);
        let context = create_test_context();

        let action = evaluator.evaluate(&context).await;
        assert_eq!(action, PolicyAction::Approve);
    }

    #[tokio::test]
    async fn test_evaluate_time_window_expired() {
        let policy = ApprovalPolicy {
            id: Uuid::new_v4(),
            name: "Expired window".to_string(),
            priority: 1,
            match_type: PolicyMatchType::TimeWindow { seconds: 60 },
            action: PolicyAction::Approve,
            enabled: true,
            created_at: Utc::now() - chrono::Duration::seconds(120), // Created 2 minutes ago
        };

        let evaluator = PolicyEvaluator::with_policies(vec![policy], None);
        let context = create_test_context();

        // Should fall through to pending since window expired
        let action = evaluator.evaluate(&context).await;
        assert_eq!(action, PolicyAction::Pending);
    }

    #[tokio::test]
    async fn test_add_and_remove_policy() {
        let evaluator = PolicyEvaluator::new(None);

        // Initially no policies
        assert!(evaluator.get_policies().await.is_empty());

        // Add a policy
        let policy = ApprovalPolicy::new(
            "Test".to_string(),
            1,
            PolicyMatchType::Any,
            PolicyAction::Approve,
        );
        let policy_id = policy.id;
        evaluator.add_policy(policy).await;

        assert_eq!(evaluator.get_policies().await.len(), 1);

        // Remove the policy
        assert!(evaluator.remove_policy(&policy_id).await);
        assert!(evaluator.get_policies().await.is_empty());

        // Removing again should return false
        assert!(!evaluator.remove_policy(&policy_id).await);
    }

    #[tokio::test]
    async fn test_totp_policy_with_valid_code() {
        // The secret must be at least 128 bits (16 bytes) for TOTP
        let secret = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ".to_string();

        let policy = ApprovalPolicy::new(
            "TOTP Required".to_string(),
            1,
            PolicyMatchType::Totp,
            PolicyAction::Approve,
        );

        let evaluator = PolicyEvaluator::with_policies(vec![policy], Some(secret.clone()));

        // Generate a valid code
        let secret_bytes = totp_rs::Secret::Encoded(secret).to_bytes().unwrap();
        let totp = totp_rs::TOTP::new(
            totp_rs::Algorithm::SHA1,
            6,
            1,
            30,
            secret_bytes,
            Some("ROCI".to_string()),
            "agent".to_string(),
        )
        .unwrap();
        let valid_code = totp.generate_current().unwrap();

        let context = RegistrationContext {
            hostname: "test".to_string(),
            ip_address: IpAddr::from_str("192.168.1.1").unwrap(),
            totp_code: Some(valid_code),
        };

        let action = evaluator.evaluate(&context).await;
        assert_eq!(action, PolicyAction::Approve);
    }

    #[tokio::test]
    async fn test_totp_policy_without_code() {
        // The secret must be at least 128 bits (16 bytes) for TOTP
        let secret = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ".to_string();

        let policy = ApprovalPolicy::new(
            "TOTP Required".to_string(),
            1,
            PolicyMatchType::Totp,
            PolicyAction::Approve,
        );

        let evaluator = PolicyEvaluator::with_policies(vec![policy], Some(secret));

        let context = RegistrationContext {
            hostname: "test".to_string(),
            ip_address: IpAddr::from_str("192.168.1.1").unwrap(),
            totp_code: None, // No code provided
        };

        // Should fall through to pending
        let action = evaluator.evaluate(&context).await;
        assert_eq!(action, PolicyAction::Pending);
    }
}
