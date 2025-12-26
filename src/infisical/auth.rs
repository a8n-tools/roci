//! User authentication and authorization via Infisical.

use serde::{Deserialize, Serialize};
use tracing::debug;

use super::client::InfisicalClient;
use crate::error::RociError;

/// Information about an authenticated user.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UserInfo {
    /// User's unique identifier.
    pub id: String,
    /// User's email address.
    pub email: String,
    /// User's display name.
    pub name: String,
    /// Organization ID the user belongs to.
    #[serde(default)]
    pub org_id: Option<String>,
}

/// Response from identity lookup.
#[derive(Debug, Deserialize)]
struct IdentityResponse {
    identity: IdentityData,
}

/// Identity data from Infisical.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct IdentityData {
    id: String,
    #[allow(dead_code)]
    role: Option<String>,
    org_id: String,
    #[allow(dead_code)]
    identity_id: Option<String>,
    identity: Option<IdentityInfo>,
}

/// Nested identity information.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct IdentityInfo {
    name: String,
    #[allow(dead_code)]
    id: String,
    #[allow(dead_code)]
    org_id: String,
}

/// Project membership information.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProjectMembership {
    #[allow(dead_code)]
    id: String,
    #[allow(dead_code)]
    role: String,
    project_id: String,
}

/// Response from project memberships list.
#[derive(Debug, Deserialize)]
struct ProjectMembershipsResponse {
    memberships: Vec<ProjectMembership>,
}

/// Token validation response (for user tokens).
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TokenValidationResponse {
    user: Option<TokenUserInfo>,
}

/// User info from token validation.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TokenUserInfo {
    id: String,
    email: String,
    first_name: Option<String>,
    last_name: Option<String>,
}

impl InfisicalClient {
    /// Get information about the current identity (machine identity).
    ///
    /// This returns information about the machine identity used for authentication.
    pub async fn get_identity(&self, identity_id: &str) -> Result<UserInfo, RociError> {
        let url = format!("/api/v1/identities/{}", urlencoding::encode(identity_id));

        debug!("Fetching identity {}", identity_id);

        let response = self.get(&url).await?;
        let data: IdentityResponse = response.json().await.map_err(|e| {
            RociError::Connection(format!("Failed to parse identity response: {}", e))
        })?;

        let name = data
            .identity
            .identity
            .map(|i| i.name)
            .unwrap_or_else(|| "Unknown".to_string());

        Ok(UserInfo {
            id: data.identity.id,
            email: format!("{}@identity.infisical", identity_id),
            name,
            org_id: Some(data.identity.org_id),
        })
    }

    /// Validate a user's session token and get their information.
    ///
    /// This validates a token that a user obtained from Infisical's web UI
    /// or authentication flow.
    ///
    /// Note: This requires the token to be passed directly; it does not use
    /// the machine identity token.
    pub async fn validate_user_token(&self, token: &str) -> Result<UserInfo, RociError> {
        let url = format!("{}/api/v2/users/me", self.base_url());

        debug!("Validating user token");

        let response = reqwest::Client::new()
            .get(&url)
            .header("Authorization", format!("Bearer {}", token))
            .send()
            .await
            .map_err(|e| {
                RociError::Connection(format!("Token validation request failed: {}", e))
            })?;

        if !response.status().is_success() {
            return Err(RociError::Connection(format!(
                "Invalid token: {}",
                response.status()
            )));
        }

        let data: TokenValidationResponse = response
            .json()
            .await
            .map_err(|e| RociError::Connection(format!("Failed to parse token response: {}", e)))?;

        let user = data.user.ok_or_else(|| {
            RociError::Connection("Token validation returned no user".to_string())
        })?;

        let name = match (user.first_name, user.last_name) {
            (Some(first), Some(last)) => format!("{} {}", first, last),
            (Some(first), None) => first,
            (None, Some(last)) => last,
            (None, None) => user.email.clone(),
        };

        Ok(UserInfo {
            id: user.id,
            email: user.email,
            name,
            org_id: None,
        })
    }

    /// Check if an identity has access to a specific project.
    ///
    /// # Arguments
    ///
    /// * `identity_id` - The identity to check
    /// * `project_id` - The project to check access for
    pub async fn check_project_access(
        &self,
        identity_id: &str,
        project_id: &str,
    ) -> Result<bool, RociError> {
        // Get project memberships for the identity
        let url = format!(
            "/api/v2/identities/{}/identity-memberships",
            urlencoding::encode(identity_id)
        );

        debug!(
            "Checking project access for identity {} to project {}",
            identity_id, project_id
        );

        let response = self.get(&url).await?;
        let data: ProjectMembershipsResponse = response
            .json()
            .await
            .map_err(|e| RociError::Connection(format!("Failed to parse memberships: {}", e)))?;

        // Check if any membership matches the project
        let has_access = data.memberships.iter().any(|m| m.project_id == project_id);

        Ok(has_access)
    }

    /// Get all projects an identity has access to.
    pub async fn get_accessible_projects(
        &self,
        identity_id: &str,
    ) -> Result<Vec<String>, RociError> {
        let url = format!(
            "/api/v2/identities/{}/identity-memberships",
            urlencoding::encode(identity_id)
        );

        debug!("Getting accessible projects for identity {}", identity_id);

        let response = self.get(&url).await?;
        let data: ProjectMembershipsResponse = response
            .json()
            .await
            .map_err(|e| RociError::Connection(format!("Failed to parse memberships: {}", e)))?;

        Ok(data.memberships.into_iter().map(|m| m.project_id).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_user_info_serialization() {
        let user = UserInfo {
            id: "user123".to_string(),
            email: "user@example.com".to_string(),
            name: "Test User".to_string(),
            org_id: Some("org456".to_string()),
        };

        let json = serde_json::to_string(&user).unwrap();
        assert!(json.contains("user123"));
        assert!(json.contains("user@example.com"));
        assert!(json.contains("Test User"));

        let parsed: UserInfo = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.id, "user123");
        assert_eq!(parsed.email, "user@example.com");
    }

    #[test]
    fn test_user_info_without_org() {
        let json = r#"{
            "id": "u1",
            "email": "test@test.com",
            "name": "Test"
        }"#;

        let user: UserInfo = serde_json::from_str(json).unwrap();
        assert_eq!(user.id, "u1");
        assert!(user.org_id.is_none());
    }
}
