//! Secrets management for Infisical.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};
use tracing::debug;

use super::client::InfisicalClient;
use crate::error::RociError;

/// A secret from Infisical.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Secret {
    /// The secret key/name.
    pub key: String,
    /// The secret value.
    pub value: String,
    /// Version number of the secret.
    pub version: i32,
    /// Optional comment/description.
    #[serde(default)]
    pub comment: Option<String>,
}

/// Response from listing secrets.
#[derive(Debug, Deserialize)]
struct ListSecretsResponse {
    secrets: Vec<SecretEntry>,
    #[allow(dead_code)]
    imports: Option<Vec<serde_json::Value>>,
}

/// A secret entry from the API.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SecretEntry {
    #[allow(dead_code)]
    id: String,
    secret_key: String,
    secret_value: String,
    version: i32,
    #[allow(dead_code)]
    #[serde(default)]
    secret_comment: Option<String>,
}

/// Response from creating/updating a secret.
#[derive(Debug, Deserialize)]
struct SecretResponse {
    secret: SecretEntry,
}

/// Request body for creating a secret.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct CreateSecretRequest {
    project_id: String,
    environment: String,
    secret_value: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    secret_path: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    secret_comment: Option<String>,
    #[serde(rename = "type")]
    secret_type: String,
}

/// Request body for updating a secret.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct UpdateSecretRequest {
    project_id: String,
    environment: String,
    secret_value: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    secret_path: Option<String>,
    #[serde(rename = "type")]
    secret_type: String,
}

/// Request body for deleting a secret.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct DeleteSecretRequest {
    project_id: String,
    environment: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    secret_path: Option<String>,
    #[serde(rename = "type")]
    secret_type: String,
}

impl InfisicalClient {
    /// Get all secrets for a project and environment.
    ///
    /// # Arguments
    ///
    /// * `project_id` - The Infisical project ID
    /// * `env` - The environment slug (e.g., "dev", "staging", "production")
    /// * `path` - Optional secret path (defaults to "/")
    pub async fn get_secrets(
        &self,
        project_id: &str,
        env: &str,
        path: Option<&str>,
    ) -> Result<Vec<Secret>, RociError> {
        let secret_path = path.unwrap_or("/");
        let url = format!(
            "/api/v4/secrets?projectId={}&environment={}&secretPath={}&viewSecretValue=true",
            urlencoding::encode(project_id),
            urlencoding::encode(env),
            urlencoding::encode(secret_path),
        );

        debug!(
            "Fetching secrets for project {} env {} path {}",
            project_id, env, secret_path
        );

        let response = self.get(&url).await?;
        let data: ListSecretsResponse = response.json().await.map_err(|e| {
            RociError::Connection(format!("Failed to parse secrets response: {}", e))
        })?;

        let secrets = data
            .secrets
            .into_iter()
            .map(|s| Secret {
                key: s.secret_key,
                value: s.secret_value,
                version: s.version,
                comment: s.secret_comment,
            })
            .collect();

        Ok(secrets)
    }

    /// Get a single secret by key.
    ///
    /// # Arguments
    ///
    /// * `project_id` - The Infisical project ID
    /// * `env` - The environment slug
    /// * `key` - The secret key/name
    /// * `path` - Optional secret path (defaults to "/")
    pub async fn get_secret(
        &self,
        project_id: &str,
        env: &str,
        key: &str,
        path: Option<&str>,
    ) -> Result<Secret, RociError> {
        let secret_path = path.unwrap_or("/");
        let url = format!(
            "/api/v4/secrets/{}?projectId={}&environment={}&secretPath={}&viewSecretValue=true",
            urlencoding::encode(key),
            urlencoding::encode(project_id),
            urlencoding::encode(env),
            urlencoding::encode(secret_path),
        );

        debug!(
            "Fetching secret {} for project {} env {}",
            key, project_id, env
        );

        let response = self.get(&url).await?;
        let data: SecretResponse = response.json().await.map_err(|e| {
            RociError::Connection(format!("Failed to parse secret response: {}", e))
        })?;

        Ok(Secret {
            key: data.secret.secret_key,
            value: data.secret.secret_value,
            version: data.secret.version,
            comment: data.secret.secret_comment,
        })
    }

    /// Create a new secret.
    ///
    /// # Arguments
    ///
    /// * `project_id` - The Infisical project ID
    /// * `env` - The environment slug
    /// * `key` - The secret key/name
    /// * `value` - The secret value
    /// * `path` - Optional secret path (defaults to "/")
    pub async fn create_secret(
        &self,
        project_id: &str,
        env: &str,
        key: &str,
        value: &str,
        path: Option<&str>,
    ) -> Result<Secret, RociError> {
        let url = format!("/api/v4/secrets/{}", urlencoding::encode(key));

        let body = CreateSecretRequest {
            project_id: project_id.to_string(),
            environment: env.to_string(),
            secret_value: value.to_string(),
            secret_path: path.map(String::from),
            secret_comment: None,
            secret_type: "shared".to_string(),
        };

        debug!(
            "Creating secret {} for project {} env {}",
            key, project_id, env
        );

        let response = self.post(&url, &body).await?;
        let data: SecretResponse = response.json().await.map_err(|e| {
            RociError::Connection(format!("Failed to parse create response: {}", e))
        })?;

        Ok(Secret {
            key: data.secret.secret_key,
            value: data.secret.secret_value,
            version: data.secret.version,
            comment: data.secret.secret_comment,
        })
    }

    /// Update an existing secret.
    ///
    /// # Arguments
    ///
    /// * `project_id` - The Infisical project ID
    /// * `env` - The environment slug
    /// * `key` - The secret key/name
    /// * `value` - The new secret value
    /// * `path` - Optional secret path (defaults to "/")
    pub async fn update_secret(
        &self,
        project_id: &str,
        env: &str,
        key: &str,
        value: &str,
        path: Option<&str>,
    ) -> Result<Secret, RociError> {
        let url = format!("/api/v4/secrets/{}", urlencoding::encode(key));

        let body = UpdateSecretRequest {
            project_id: project_id.to_string(),
            environment: env.to_string(),
            secret_value: value.to_string(),
            secret_path: path.map(String::from),
            secret_type: "shared".to_string(),
        };

        debug!(
            "Updating secret {} for project {} env {}",
            key, project_id, env
        );

        let response = self.patch(&url, &body).await?;
        let data: SecretResponse = response.json().await.map_err(|e| {
            RociError::Connection(format!("Failed to parse update response: {}", e))
        })?;

        Ok(Secret {
            key: data.secret.secret_key,
            value: data.secret.secret_value,
            version: data.secret.version,
            comment: data.secret.secret_comment,
        })
    }

    /// Create or update a secret (upsert).
    ///
    /// Tries to create the secret first, falls back to update if it exists.
    pub async fn set_secret(
        &self,
        project_id: &str,
        env: &str,
        key: &str,
        value: &str,
        path: Option<&str>,
    ) -> Result<Secret, RociError> {
        // Try to create first
        match self.create_secret(project_id, env, key, value, path).await {
            Ok(secret) => Ok(secret),
            Err(e) => {
                // If creation failed (likely already exists), try update
                if e.to_string().contains("already exists") || e.to_string().contains("409") {
                    self.update_secret(project_id, env, key, value, path).await
                } else {
                    Err(e)
                }
            }
        }
    }

    /// Delete a secret.
    ///
    /// # Arguments
    ///
    /// * `project_id` - The Infisical project ID
    /// * `env` - The environment slug
    /// * `key` - The secret key/name
    /// * `path` - Optional secret path (defaults to "/")
    pub async fn delete_secret(
        &self,
        project_id: &str,
        env: &str,
        key: &str,
        path: Option<&str>,
    ) -> Result<(), RociError> {
        let url = format!("/api/v4/secrets/{}", urlencoding::encode(key));

        let body = DeleteSecretRequest {
            project_id: project_id.to_string(),
            environment: env.to_string(),
            secret_path: path.map(String::from),
            secret_type: "shared".to_string(),
        };

        debug!(
            "Deleting secret {} for project {} env {}",
            key, project_id, env
        );

        let _ = self.delete(&url, &body).await?;

        Ok(())
    }

    /// Get secrets as a HashMap for easy lookup.
    pub async fn get_secrets_map(
        &self,
        project_id: &str,
        env: &str,
        path: Option<&str>,
    ) -> Result<HashMap<String, String>, RociError> {
        let secrets = self.get_secrets(project_id, env, path).await?;
        Ok(secrets.into_iter().map(|s| (s.key, s.value)).collect())
    }
}

// =============================================================================
// Application Definition Storage
// =============================================================================

/// Application definition stored in Infisical.
///
/// This represents the full configuration for a deployed application,
/// including its compose configuration and metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApplicationDefinition {
    /// Application URI (unique identifier).
    pub uri: String,
    /// Human-readable name.
    pub name: String,
    /// Template name used (e.g., "nginx", "postgres").
    pub template_name: String,
    /// Template version.
    pub template_version: String,
    /// Target agent ID.
    pub agent_id: String,
    /// Configuration variables (non-secret).
    pub variables: HashMap<String, String>,
    /// Secret references (keys only, values fetched separately).
    pub secret_refs: Vec<String>,
    /// Rendered compose YAML.
    pub compose_yaml: String,
    /// When the application was created.
    pub created_at: String,
    /// When the application was last updated.
    pub updated_at: String,
}

/// Prefix for application definition secrets.
const APP_PREFIX: &str = "app:";

/// Path for storing application definitions.
const APP_PATH: &str = "/roci/applications";

impl InfisicalClient {
    /// Get an application definition by URI.
    ///
    /// # Arguments
    ///
    /// * `project_id` - The Infisical project ID for ROCI
    /// * `env` - The environment slug
    /// * `uri` - The application URI
    pub async fn get_application(
        &self,
        project_id: &str,
        env: &str,
        uri: &str,
    ) -> Result<ApplicationDefinition, RociError> {
        let key = format!("{}{}", APP_PREFIX, uri.replace(['/', ':'], "_"));

        debug!("Fetching application definition for {}", uri);

        let secret = self
            .get_secret(project_id, env, &key, Some(APP_PATH))
            .await?;

        serde_json::from_str(&secret.value).map_err(|e| {
            RociError::Config(format!("Failed to parse application definition: {}", e))
        })
    }

    /// Save an application definition.
    ///
    /// # Arguments
    ///
    /// * `project_id` - The Infisical project ID for ROCI
    /// * `env` - The environment slug
    /// * `app` - The application definition to save
    pub async fn save_application(
        &self,
        project_id: &str,
        env: &str,
        app: &ApplicationDefinition,
    ) -> Result<(), RociError> {
        let key = format!("{}{}", APP_PREFIX, app.uri.replace(['/', ':'], "_"));

        let value = serde_json::to_string(app)
            .map_err(|e| RociError::Config(format!("Failed to serialize application: {}", e)))?;

        debug!("Saving application definition for {}", app.uri);

        self.set_secret(project_id, env, &key, &value, Some(APP_PATH))
            .await?;

        Ok(())
    }

    /// Delete an application definition.
    ///
    /// # Arguments
    ///
    /// * `project_id` - The Infisical project ID for ROCI
    /// * `env` - The environment slug
    /// * `uri` - The application URI
    pub async fn delete_application(
        &self,
        project_id: &str,
        env: &str,
        uri: &str,
    ) -> Result<(), RociError> {
        let key = format!("{}{}", APP_PREFIX, uri.replace(['/', ':'], "_"));

        debug!("Deleting application definition for {}", uri);

        self.delete_secret(project_id, env, &key, Some(APP_PATH))
            .await
    }

    /// List all application definitions.
    ///
    /// # Arguments
    ///
    /// * `project_id` - The Infisical project ID for ROCI
    /// * `env` - The environment slug
    pub async fn list_applications(
        &self,
        project_id: &str,
        env: &str,
    ) -> Result<Vec<ApplicationDefinition>, RociError> {
        debug!("Listing all application definitions");

        let secrets = self.get_secrets(project_id, env, Some(APP_PATH)).await?;

        let mut apps = Vec::new();
        for secret in secrets {
            if secret.key.starts_with(APP_PREFIX) {
                match serde_json::from_str(&secret.value) {
                    Ok(app) => apps.push(app),
                    Err(e) => {
                        tracing::warn!(
                            "Failed to parse application definition {}: {}",
                            secret.key,
                            e
                        );
                    }
                }
            }
        }

        Ok(apps)
    }

    /// Get application secrets (the actual secret values).
    ///
    /// Given an application definition, fetch all the referenced secrets.
    pub async fn get_application_secrets(
        &self,
        project_id: &str,
        env: &str,
        app: &ApplicationDefinition,
    ) -> Result<HashMap<String, String>, RociError> {
        let mut secrets = HashMap::new();

        for key in &app.secret_refs {
            match self.get_secret(project_id, env, key, None).await {
                Ok(secret) => {
                    secrets.insert(key.clone(), secret.value);
                }
                Err(e) => {
                    tracing::warn!("Failed to fetch secret {}: {}", key, e);
                }
            }
        }

        Ok(secrets)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_secret_serialization() {
        let secret = Secret {
            key: "DB_PASSWORD".to_string(),
            value: "supersecret".to_string(),
            version: 1,
            comment: Some("Database password".to_string()),
        };

        let json = serde_json::to_string(&secret).unwrap();
        assert!(json.contains("DB_PASSWORD"));
        assert!(json.contains("supersecret"));

        let parsed: Secret = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.key, "DB_PASSWORD");
        assert_eq!(parsed.version, 1);
    }

    #[test]
    fn test_secret_deserialization() {
        let json = r#"{
            "key": "API_KEY",
            "value": "abc123",
            "version": 3
        }"#;

        let secret: Secret = serde_json::from_str(json).unwrap();
        assert_eq!(secret.key, "API_KEY");
        assert_eq!(secret.value, "abc123");
        assert_eq!(secret.version, 3);
        assert!(secret.comment.is_none());
    }

    #[test]
    fn test_create_secret_request() {
        let req = CreateSecretRequest {
            project_id: "proj123".to_string(),
            environment: "production".to_string(),
            secret_value: "myvalue".to_string(),
            secret_path: Some("/app".to_string()),
            secret_comment: None,
            secret_type: "shared".to_string(),
        };

        let json = serde_json::to_string(&req).unwrap();
        assert!(json.contains("projectId"));
        assert!(json.contains("secretValue"));
        assert!(json.contains("secretPath"));
        assert!(!json.contains("secretComment")); // Skipped when None
    }

    #[test]
    fn test_application_definition_serialization() {
        let mut variables = HashMap::new();
        variables.insert("PORT".to_string(), "8080".to_string());

        let app = ApplicationDefinition {
            uri: "https://blog.example.com".to_string(),
            name: "Blog".to_string(),
            template_name: "nginx".to_string(),
            template_version: "1.0".to_string(),
            agent_id: "agent-123".to_string(),
            variables,
            secret_refs: vec!["DB_PASSWORD".to_string()],
            compose_yaml: "services:\n  web:\n    image: nginx".to_string(),
            created_at: "2024-01-01T00:00:00Z".to_string(),
            updated_at: "2024-01-02T00:00:00Z".to_string(),
        };

        let json = serde_json::to_string(&app).unwrap();
        assert!(json.contains("blog.example.com"));
        assert!(json.contains("nginx"));
        assert!(json.contains("DB_PASSWORD"));

        let parsed: ApplicationDefinition = serde_json::from_str(&json).unwrap();
        assert_eq!(parsed.uri, "https://blog.example.com");
        assert_eq!(parsed.template_name, "nginx");
        assert_eq!(parsed.secret_refs.len(), 1);
    }

    #[test]
    fn test_app_key_generation() {
        let uri = "https://blog.example.com/path";
        let key = format!("{}{}", APP_PREFIX, uri.replace('/', "_").replace(':', "_"));
        // https://blog.example.com/path -> https___blog.example.com_path
        // The : becomes _ and each / becomes _
        assert_eq!(key, "app:https___blog.example.com_path");
    }
}
