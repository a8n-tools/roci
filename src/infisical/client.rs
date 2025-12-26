//! Infisical API client with Universal Auth authentication.

use std::sync::Arc;
use std::time::{Duration, Instant};

use reqwest::Client;
use serde::{Deserialize, Serialize};
use tokio::sync::RwLock;
use tracing::{debug, info, warn};

use crate::error::RociError;

/// Default token expiry margin (refresh 5 minutes before expiry).
const TOKEN_EXPIRY_MARGIN: Duration = Duration::from_secs(300);

/// Authentication token with expiry tracking.
#[derive(Debug, Clone)]
struct AuthToken {
    /// The access token.
    access_token: String,
    /// When this token expires.
    expires_at: Instant,
}

impl AuthToken {
    /// Check if the token is still valid (with margin).
    fn is_valid(&self) -> bool {
        Instant::now() + TOKEN_EXPIRY_MARGIN < self.expires_at
    }
}

/// Response from Universal Auth login.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct LoginResponse {
    access_token: String,
    expires_in: u64,
    #[allow(dead_code)]
    token_type: String,
    #[allow(dead_code)]
    access_token_max_ttl: Option<u64>,
}

/// Infisical API client.
///
/// Uses Universal Auth (machine identities) to authenticate with Infisical.
/// The client automatically manages token refresh when tokens expire.
pub struct InfisicalClient {
    /// Base URL for the Infisical API.
    base_url: String,
    /// Client ID for Universal Auth.
    client_id: String,
    /// Client Secret for Universal Auth.
    client_secret: String,
    /// HTTP client.
    http: Client,
    /// Current authentication token.
    token: Arc<RwLock<Option<AuthToken>>>,
}

impl InfisicalClient {
    /// Create a new Infisical client.
    ///
    /// This does not authenticate immediately; authentication happens
    /// on the first API call.
    pub async fn new(
        base_url: &str,
        client_id: &str,
        client_secret: &str,
    ) -> Result<Self, RociError> {
        let http = Client::builder()
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| RociError::Connection(format!("Failed to create HTTP client: {}", e)))?;

        let client = Self {
            base_url: base_url.trim_end_matches('/').to_string(),
            client_id: client_id.to_string(),
            client_secret: client_secret.to_string(),
            http,
            token: Arc::new(RwLock::new(None)),
        };

        Ok(client)
    }

    /// Authenticate with Infisical and get an access token.
    async fn authenticate(&self) -> Result<AuthToken, RociError> {
        info!("Authenticating with Infisical");

        let url = format!("{}/api/v1/auth/universal-auth/login", self.base_url);

        let response = self
            .http
            .post(&url)
            .header("Content-Type", "application/x-www-form-urlencoded")
            .body(format!(
                "clientId={}&clientSecret={}",
                urlencoding::encode(&self.client_id),
                urlencoding::encode(&self.client_secret)
            ))
            .send()
            .await
            .map_err(|e| RociError::Connection(format!("Infisical auth request failed: {}", e)))?;

        if !response.status().is_success() {
            let status = response.status();
            let body = response.text().await.unwrap_or_default();
            return Err(RociError::Connection(format!(
                "Infisical authentication failed ({}): {}",
                status, body
            )));
        }

        let login: LoginResponse = response
            .json()
            .await
            .map_err(|e| RociError::Connection(format!("Failed to parse auth response: {}", e)))?;

        let expires_at = Instant::now() + Duration::from_secs(login.expires_in);

        debug!(
            "Infisical authentication successful, token expires in {} seconds",
            login.expires_in
        );

        Ok(AuthToken {
            access_token: login.access_token,
            expires_at,
        })
    }

    /// Ensure we have a valid token, refreshing if necessary.
    pub async fn ensure_authenticated(&self) -> Result<String, RociError> {
        // Check if we have a valid token
        {
            let token = self.token.read().await;
            if let Some(ref t) = *token {
                if t.is_valid() {
                    return Ok(t.access_token.clone());
                }
            }
        }

        // Need to refresh - acquire write lock
        let mut token = self.token.write().await;

        // Double-check after acquiring write lock
        if let Some(ref t) = *token {
            if t.is_valid() {
                return Ok(t.access_token.clone());
            }
        }

        // Authenticate and store new token
        let new_token = self.authenticate().await?;
        let access_token = new_token.access_token.clone();
        *token = Some(new_token);

        Ok(access_token)
    }

    /// Make an authenticated GET request.
    pub(crate) async fn get(&self, path: &str) -> Result<reqwest::Response, RociError> {
        let token = self.ensure_authenticated().await?;
        let url = format!("{}{}", self.base_url, path);

        debug!("GET {}", url);

        let response = self
            .http
            .get(&url)
            .header("Authorization", format!("Bearer {}", token))
            .send()
            .await
            .map_err(|e| RociError::Connection(format!("Request failed: {}", e)))?;

        self.check_response(response).await
    }

    /// Make an authenticated POST request.
    pub(crate) async fn post<T: Serialize>(
        &self,
        path: &str,
        body: &T,
    ) -> Result<reqwest::Response, RociError> {
        let token = self.ensure_authenticated().await?;
        let url = format!("{}{}", self.base_url, path);

        debug!("POST {}", url);

        let response = self
            .http
            .post(&url)
            .header("Authorization", format!("Bearer {}", token))
            .json(body)
            .send()
            .await
            .map_err(|e| RociError::Connection(format!("Request failed: {}", e)))?;

        self.check_response(response).await
    }

    /// Make an authenticated PATCH request.
    pub(crate) async fn patch<T: Serialize>(
        &self,
        path: &str,
        body: &T,
    ) -> Result<reqwest::Response, RociError> {
        let token = self.ensure_authenticated().await?;
        let url = format!("{}{}", self.base_url, path);

        debug!("PATCH {}", url);

        let response = self
            .http
            .patch(&url)
            .header("Authorization", format!("Bearer {}", token))
            .json(body)
            .send()
            .await
            .map_err(|e| RociError::Connection(format!("Request failed: {}", e)))?;

        self.check_response(response).await
    }

    /// Make an authenticated DELETE request.
    pub(crate) async fn delete<T: Serialize>(
        &self,
        path: &str,
        body: &T,
    ) -> Result<reqwest::Response, RociError> {
        let token = self.ensure_authenticated().await?;
        let url = format!("{}{}", self.base_url, path);

        debug!("DELETE {}", url);

        let response = self
            .http
            .delete(&url)
            .header("Authorization", format!("Bearer {}", token))
            .json(body)
            .send()
            .await
            .map_err(|e| RociError::Connection(format!("Request failed: {}", e)))?;

        self.check_response(response).await
    }

    /// Check response status and convert errors.
    async fn check_response(
        &self,
        response: reqwest::Response,
    ) -> Result<reqwest::Response, RociError> {
        let status = response.status();

        if status.is_success() {
            return Ok(response);
        }

        // Handle specific error cases
        match status.as_u16() {
            401 => {
                // Token might be expired, clear it for next retry
                warn!("Infisical returned 401, clearing token");
                let mut token = self.token.write().await;
                *token = None;
                Err(RociError::Connection(
                    "Infisical authentication failed".to_string(),
                ))
            }
            403 => Err(RociError::Connection(
                "Infisical access denied: insufficient permissions".to_string(),
            )),
            404 => {
                let body = response.text().await.unwrap_or_default();
                Err(RociError::Connection(format!(
                    "Infisical resource not found: {}",
                    body
                )))
            }
            _ => {
                let body = response.text().await.unwrap_or_default();
                Err(RociError::Connection(format!(
                    "Infisical API error ({}): {}",
                    status, body
                )))
            }
        }
    }

    /// Get the base URL.
    pub fn base_url(&self) -> &str {
        &self.base_url
    }
}

impl std::fmt::Debug for InfisicalClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("InfisicalClient")
            .field("base_url", &self.base_url)
            .field("client_id", &self.client_id)
            .field("client_secret", &"[REDACTED]")
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_client_creation() {
        let client = InfisicalClient::new(
            "https://app.infisical.com",
            "test-client-id",
            "test-client-secret",
        )
        .await
        .unwrap();

        assert_eq!(client.base_url(), "https://app.infisical.com");
    }

    #[tokio::test]
    async fn test_client_strips_trailing_slash() {
        let client = InfisicalClient::new(
            "https://app.infisical.com/",
            "test-client-id",
            "test-client-secret",
        )
        .await
        .unwrap();

        assert_eq!(client.base_url(), "https://app.infisical.com");
    }

    #[test]
    fn test_token_validity() {
        let valid_token = AuthToken {
            access_token: "test".to_string(),
            expires_at: Instant::now() + Duration::from_secs(3600),
        };
        assert!(valid_token.is_valid());

        let expired_token = AuthToken {
            access_token: "test".to_string(),
            expires_at: Instant::now() - Duration::from_secs(1),
        };
        assert!(!expired_token.is_valid());

        let expiring_soon_token = AuthToken {
            access_token: "test".to_string(),
            expires_at: Instant::now() + Duration::from_secs(60), // Within margin
        };
        assert!(!expiring_soon_token.is_valid());
    }

    #[test]
    fn test_client_debug() {
        // Ensure client secret is not leaked in debug output
        let format = format!(
            "{:?}",
            InfisicalClient {
                base_url: "https://test.com".to_string(),
                client_id: "id".to_string(),
                client_secret: "super-secret".to_string(),
                http: Client::new(),
                token: Arc::new(RwLock::new(None)),
            }
        );
        assert!(format.contains("[REDACTED]"));
        assert!(!format.contains("super-secret"));
    }
}
