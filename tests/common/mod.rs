//! Common test utilities and helpers for integration tests.
//!
//! This module provides a test environment with testcontainers for PostgreSQL,
//! as well as helpers for starting test servers and agents.

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread::JoinHandle as ThreadJoinHandle;

use sqlx::PgPool;
use testcontainers::runners::AsyncRunner;
use testcontainers::ContainerAsync;
use testcontainers::ImageExt;
use testcontainers_modules::postgres::Postgres;
use tokio::sync::RwLock;

/// Test environment with PostgreSQL container.
pub struct TestEnvironment {
    /// PostgreSQL container
    _postgres: ContainerAsync<Postgres>,
    /// Database connection URL
    pub db_url: String,
    /// Database connection pool
    pub db_pool: PgPool,
}

impl TestEnvironment {
    /// Create a new test environment with a PostgreSQL container.
    pub async fn new() -> Self {
        // Start PostgreSQL 16 container (has gen_random_uuid() built-in)
        let postgres = Postgres::default()
            .with_tag("16-alpine")
            .start()
            .await
            .expect("Failed to start PostgreSQL container");

        let host = postgres.get_host().await.expect("Failed to get host");
        let port = postgres
            .get_host_port_ipv4(5432)
            .await
            .expect("Failed to get port");

        let db_url = format!("postgres://postgres:postgres@{}:{}/postgres", host, port);

        // Connect and run migrations
        let db_pool = sqlx::postgres::PgPoolOptions::new()
            .max_connections(5)
            .connect(&db_url)
            .await
            .expect("Failed to connect to database");

        // Run migrations
        sqlx::migrate!("./migrations")
            .run(&db_pool)
            .await
            .expect("Failed to run migrations");

        Self {
            _postgres: postgres,
            db_url,
            db_pool,
        }
    }

    /// Get the database URL.
    pub fn db_url(&self) -> &str {
        &self.db_url
    }

    /// Get the database pool.
    #[allow(dead_code)]
    pub fn db_pool(&self) -> &PgPool {
        &self.db_pool
    }
}

/// Handle for a running test server.
///
/// The server runs in a separate thread with its own tokio runtime.
pub struct TestServerHandle {
    /// Server URL
    pub url: String,
    /// Server port
    pub port: u16,
    /// Thread handle (we don't join it, but hold it to keep the server alive)
    _handle: ThreadJoinHandle<()>,
}

impl TestServerHandle {
    /// Get the server URL.
    #[allow(dead_code)]
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Get the API URL.
    pub fn api_url(&self) -> String {
        format!("{}/api/v1", self.url)
    }

    /// Get the WebSocket URL for agent connections.
    pub fn ws_url(&self) -> String {
        format!("ws://127.0.0.1:{}/ws/agent", self.port)
    }
}

/// Find an available port for testing.
pub fn find_available_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .expect("Failed to bind to port")
        .local_addr()
        .expect("Failed to get local address")
        .port()
}

/// Start a test server on a random port.
///
/// This starts the ROCI server in a separate thread with its own tokio runtime,
/// since actix-web requires !Send types.
pub async fn start_test_server(env: &TestEnvironment) -> TestServerHandle {
    let port = find_available_port();
    let db_url = env.db_url().to_string();
    let url = format!("http://127.0.0.1:{}", port);

    // Start server in a separate thread with its own runtime
    let handle = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("Failed to create tokio runtime for test server");

        rt.block_on(async {
            let config = roci::ServerConfig::new(port, db_url);
            if let Err(e) = roci::server::run_server(config).await {
                eprintln!("Test server error: {}", e);
            }
        });
    });

    // Wait for server to be ready
    wait_for_server(&url, 50).await;

    TestServerHandle {
        url,
        port,
        _handle: handle,
    }
}

/// Wait for a server to be ready by polling the health endpoint.
async fn wait_for_server(url: &str, max_attempts: u32) {
    let client = reqwest::Client::new();
    let health_url = format!("{}/api/v1/health/lite", url);

    for i in 0..max_attempts {
        match client.get(&health_url).send().await {
            Ok(resp) if resp.status().is_success() => {
                return;
            }
            _ => {
                if i == max_attempts - 1 {
                    panic!("Server failed to start after {} attempts", max_attempts);
                }
                tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
            }
        }
    }
}

/// Handle for a running test agent.
#[allow(dead_code)]
pub struct TestAgentHandle {
    /// Agent ID (assigned after registration)
    pub id: Arc<RwLock<Option<String>>>,
    /// Volume base path
    pub volume_base: PathBuf,
    /// Thread handle
    _handle: ThreadJoinHandle<()>,
}

impl TestAgentHandle {
    /// Get the agent ID (if registered).
    #[allow(dead_code)]
    pub async fn agent_id(&self) -> Option<String> {
        self.id.read().await.clone()
    }
}

/// Start a test agent connected to the server.
///
/// # Arguments
///
/// * `server_url` - WebSocket URL of the server
/// * `volume_base` - Base path for volumes
#[allow(dead_code)]
pub async fn start_test_agent(server_url: &str, volume_base: &Path) -> TestAgentHandle {
    let agent_id = Arc::new(RwLock::new(None));
    let volume_base_path = volume_base.to_path_buf();
    let ws_url = server_url.to_string();

    // Ensure volume base exists
    std::fs::create_dir_all(&volume_base_path).expect("Failed to create volume base");

    // Start agent in a separate thread
    let handle = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("Failed to create tokio runtime for test agent");

        rt.block_on(async {
            let config = roci::AgentConfig {
                server_url: ws_url,
                volume_base: volume_base_path,
                totp: None,
            };

            match roci::Agent::new(config).await {
                Ok(agent) => {
                    if let Err(e) = agent.run().await {
                        eprintln!("Test agent error: {}", e);
                    }
                }
                Err(e) => {
                    eprintln!("Failed to create test agent: {}", e);
                }
            }
        });
    });

    TestAgentHandle {
        id: agent_id,
        volume_base: volume_base.to_path_buf(),
        _handle: handle,
    }
}

/// HTTP client for making API requests.
pub struct TestClient {
    client: reqwest::Client,
    base_url: String,
}

impl TestClient {
    /// Create a new test client.
    pub fn new(server: &TestServerHandle) -> Self {
        Self {
            client: reqwest::Client::new(),
            base_url: server.api_url(),
        }
    }

    /// GET request to an API endpoint.
    pub async fn get(&self, path: &str) -> reqwest::Response {
        self.client
            .get(format!("{}{}", self.base_url, path))
            .send()
            .await
            .expect("Failed to send GET request")
    }

    /// POST request to an API endpoint.
    pub async fn post<T: serde::Serialize>(&self, path: &str, body: &T) -> reqwest::Response {
        self.client
            .post(format!("{}{}", self.base_url, path))
            .json(body)
            .send()
            .await
            .expect("Failed to send POST request")
    }

    /// PUT request to an API endpoint.
    pub async fn put<T: serde::Serialize>(&self, path: &str, body: &T) -> reqwest::Response {
        self.client
            .put(format!("{}{}", self.base_url, path))
            .json(body)
            .send()
            .await
            .expect("Failed to send PUT request")
    }

    /// DELETE request to an API endpoint.
    pub async fn delete<T: serde::Serialize>(&self, path: &str, body: &T) -> reqwest::Response {
        self.client
            .delete(format!("{}{}", self.base_url, path))
            .json(body)
            .send()
            .await
            .expect("Failed to send DELETE request")
    }
}

/// Clean up test resources.
#[allow(dead_code)]
pub async fn cleanup_test_directory(path: &Path) {
    if path.exists() {
        std::fs::remove_dir_all(path).ok();
    }
}
