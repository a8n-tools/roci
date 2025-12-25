//! Docker Compose stack configuration for the ROCI deployment.
//!
//! This module generates the Docker Compose YAML for deploying the complete
//! ROCI stack: PostgreSQL, Infisical, and the ROCI server.

use rand::Rng;

/// The project name used for Docker Compose
pub const COMPOSE_PROJECT_NAME: &str = "roci-stack";

/// Generate a secure random password.
///
/// # Arguments
/// * `length` - The desired password length
///
/// # Returns
/// A random string containing uppercase, lowercase, digits, and special characters.
pub fn generate_secure_password(length: usize) -> String {
    const CHARSET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
    let mut rng = rand::thread_rng();
    (0..length)
        .map(|_| {
            let idx = rng.gen_range(0..CHARSET.len());
            CHARSET[idx] as char
        })
        .collect()
}

/// Generate a secure random hex string (for encryption keys).
///
/// # Arguments
/// * `bytes` - The number of random bytes (hex output will be 2x this length)
pub fn generate_hex_key(bytes: usize) -> String {
    let mut rng = rand::thread_rng();
    let random_bytes: Vec<u8> = (0..bytes).map(|_| rng.gen()).collect();
    hex::encode(&random_bytes)
}

/// Simple hex encoding (avoid adding hex crate dependency)
mod hex {
    pub fn encode(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{:02x}", b)).collect()
    }
}

/// Configuration for the ROCI stack.
#[derive(Debug, Clone)]
pub struct StackConfig {
    /// Domain or IP where ROCI will be accessible
    pub domain: String,
    /// PostgreSQL password
    pub db_password: String,
    /// Infisical encryption key (hex-encoded)
    pub infisical_encryption_key: String,
    /// Infisical auth secret (hex-encoded)
    pub infisical_auth_secret: String,
    /// JWT secret for ROCI server
    pub jwt_secret: String,
}

impl StackConfig {
    /// Create a new stack configuration with generated secrets.
    pub fn new(domain: String) -> Self {
        Self {
            domain,
            db_password: generate_secure_password(32),
            infisical_encryption_key: generate_hex_key(32), // 256-bit key
            infisical_auth_secret: generate_hex_key(32),
            jwt_secret: generate_secure_password(64),
        }
    }
}

/// Generate the Docker Compose YAML for the ROCI stack.
///
/// # Arguments
/// * `config` - The stack configuration containing domain and secrets
///
/// # Returns
/// A complete Docker Compose YAML string ready for deployment.
pub fn generate_compose_yml(config: &StackConfig) -> String {
    format!(
        r#"version: "3.8"

services:
  postgres:
    image: postgres:17
    container_name: roci-postgres
    restart: unless-stopped
    environment:
      POSTGRES_DB: roci
      POSTGRES_USER: roci
      POSTGRES_PASSWORD: "{db_password}"
    volumes:
      - postgres_data:/var/lib/postgresql/data
    healthcheck:
      test: ["CMD", "pg_isready", "-U", "roci", "-d", "roci"]
      interval: 10s
      timeout: 5s
      retries: 5
      start_period: 10s
    networks:
      - roci-network

  postgres-infisical:
    image: postgres:17
    container_name: roci-postgres-infisical
    restart: unless-stopped
    environment:
      POSTGRES_DB: infisical
      POSTGRES_USER: infisical
      POSTGRES_PASSWORD: "{db_password}"
    volumes:
      - postgres_infisical_data:/var/lib/postgresql/data
    healthcheck:
      test: ["CMD", "pg_isready", "-U", "infisical", "-d", "infisical"]
      interval: 10s
      timeout: 5s
      retries: 5
      start_period: 10s
    networks:
      - roci-network

  redis:
    image: redis:7-alpine
    container_name: roci-redis
    restart: unless-stopped
    healthcheck:
      test: ["CMD", "redis-cli", "ping"]
      interval: 10s
      timeout: 5s
      retries: 5
    networks:
      - roci-network

  infisical:
    image: infisical/infisical:latest
    container_name: roci-infisical
    restart: unless-stopped
    environment:
      ENCRYPTION_KEY: "{infisical_encryption_key}"
      AUTH_SECRET: "{infisical_auth_secret}"
      DB_CONNECTION_URI: "postgres://infisical:{db_password}@postgres-infisical:5432/infisical"
      REDIS_URL: "redis://redis:6379"
      SITE_URL: "https://{domain}:8443"
      TELEMETRY_ENABLED: "false"
    depends_on:
      postgres-infisical:
        condition: service_healthy
      redis:
        condition: service_healthy
    ports:
      - "8443:8080"
    healthcheck:
      test: ["CMD", "wget", "--no-verbose", "--tries=1", "--spider", "http://localhost:8080/api/status"]
      interval: 30s
      timeout: 10s
      retries: 5
      start_period: 60s
    networks:
      - roci-network

  roci-server:
    image: ghcr.io/a8n-tools/roci:latest
    container_name: roci-server
    restart: unless-stopped
    command: ["server", "--port", "8080"]
    environment:
      RUST_LOG: "info"
      ROCI_DATABASE_URL: "postgres://roci:{db_password}@postgres:5432/roci"
      ROCI_INFISICAL_URL: "http://infisical:8080"
      ROCI_JWT_SECRET: "{jwt_secret}"
      ROCI_DOMAIN: "{domain}"
    depends_on:
      postgres:
        condition: service_healthy
      infisical:
        condition: service_healthy
    ports:
      - "8080:8080"
    healthcheck:
      test: ["CMD", "wget", "--no-verbose", "--tries=1", "--spider", "http://localhost:8080/health"]
      interval: 30s
      timeout: 10s
      retries: 5
      start_period: 30s
    networks:
      - roci-network

networks:
  roci-network:
    driver: bridge

volumes:
  postgres_data:
  postgres_infisical_data:
"#,
        db_password = config.db_password,
        infisical_encryption_key = config.infisical_encryption_key,
        infisical_auth_secret = config.infisical_auth_secret,
        jwt_secret = config.jwt_secret,
        domain = config.domain,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_secure_password() {
        let password = generate_secure_password(32);
        assert_eq!(password.len(), 32);
        // Should only contain alphanumeric characters
        assert!(password.chars().all(|c| c.is_ascii_alphanumeric()));
    }

    #[test]
    fn test_generate_hex_key() {
        let key = generate_hex_key(32);
        assert_eq!(key.len(), 64); // 32 bytes = 64 hex chars
        assert!(key.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn test_stack_config_new() {
        let config = StackConfig::new("example.com".to_string());
        assert_eq!(config.domain, "example.com");
        assert_eq!(config.db_password.len(), 32);
        assert_eq!(config.infisical_encryption_key.len(), 64);
        assert_eq!(config.infisical_auth_secret.len(), 64);
        assert_eq!(config.jwt_secret.len(), 64);
    }

    #[test]
    fn test_generate_compose_yml() {
        let config = StackConfig {
            domain: "test.example.com".to_string(),
            db_password: "testpassword123".to_string(),
            infisical_encryption_key: "abc123".to_string(),
            infisical_auth_secret: "def456".to_string(),
            jwt_secret: "jwtsecret".to_string(),
        };

        let yml = generate_compose_yml(&config);

        // Verify key components are present
        assert!(yml.contains("postgres:17"));
        assert!(yml.contains("infisical/infisical:latest"));
        assert!(yml.contains("ghcr.io/a8n-tools/roci:latest"));
        assert!(yml.contains("testpassword123"));
        assert!(yml.contains("test.example.com"));
        assert!(yml.contains("abc123")); // encryption key
        assert!(yml.contains("def456")); // auth secret
        assert!(yml.contains("jwtsecret")); // jwt secret
    }

    #[test]
    fn test_compose_yml_valid_yaml() {
        let config = StackConfig::new("example.com".to_string());
        let yml = generate_compose_yml(&config);

        // Should be valid YAML
        let parsed: Result<serde_yaml::Value, _> = serde_yaml::from_str(&yml);
        assert!(parsed.is_ok(), "Generated YAML should be valid");
    }
}
