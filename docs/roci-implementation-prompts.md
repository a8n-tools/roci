# ROCI Implementation Prompts

This document contains a series of prompts for incrementally building the ROCI container management system. Each prompt builds on the previous ones, ensuring no orphaned code and continuous integration.

---

## Architecture Overview

The implementation is divided into **6 major phases**:

1. **Foundation** — Project setup, core types, basic infrastructure
2. **Bootstrap Mode** — Web wizard, stack deployment
3. **Server Mode** — API, Web UI, WebSocket infrastructure
4. **Agent Mode** — Docker integration, communication protocol
5. **Application Management** — Templates, deployment, lifecycle
6. **Integration & Polish** — End-to-end flows, testing, refinement

Each phase contains multiple steps, and each step has a dedicated prompt.

---

## Phase 1: Foundation

### Step 1.1: Project Initialization and Core Dependencies

````text
Create a new Rust project for ROCI, a container management system. Set up the foundational project structure with Cargo workspace configuration.

**Requirements:**

1. Initialize a Cargo project named `roci` with the following structure:
```
roci/
├── Cargo.toml
├── src/
│   ├── main.rs
│   ├── lib.rs
│   ├── cli.rs
│   ├── config.rs
│   └── error.rs
```

2. Add the following dependencies to Cargo.toml:
```toml
[package]
name = "roci"
version = "0.1.0"
edition = "2021"

[dependencies]
# CLI
clap = { version = "4", features = ["derive"] }

# Async runtime
tokio = { version = "1", features = ["full"] }

# Error handling
thiserror = "1"
anyhow = "1"

# Serialization
serde = { version = "1", features = ["derive"] }
serde_json = "1"
serde_yaml = "0.9"

# Logging
tracing = "0.1"
tracing-subscriber = { version = "0.3", features = ["env-filter"] }
```

3. In `src/cli.rs`, define a clap CLI with three subcommands:
   - `bootstrap` — with optional `--port` argument (default: 8888)
   - `server` — with optional `--port` argument (default: 8080)
   - `agent` — with required `--server` URL, required `--volume-base` path, and optional `--totp` code

4. In `src/config.rs`, create configuration structs for each mode:
   - `BootstrapConfig { port: u16 }`
   - `ServerConfig { port: u16 }`
   - `AgentConfig { server_url: String, volume_base: PathBuf, totp: Option<String> }`

5. In `src/error.rs`, create a `RociError` enum using thiserror:
   - `Config(String)` — Configuration errors
   - `Io(#[from] std::io::Error)` — IO errors
   - `Other(String)` — General errors

6. In `src/main.rs`:
   - Initialize tracing subscriber with RUST_LOG env filter
   - Parse CLI arguments
   - Match on the subcommand and log which mode is starting
   - Return `Ok(())` for now (actual mode logic comes later)

7. In `src/lib.rs`, re-export the public modules.

**Verification:**
- `cargo build` should compile successfully
- `cargo run -- --help` should show the three subcommands
- `cargo run -- bootstrap --port 9000` should log "Starting bootstrap mode on port 9000"
- `cargo run -- agent --server https://example.com --volume-base /data` should log "Starting agent mode"
````

---

### Step 1.2: Core Domain Types

````text
Building on the previous step, add core domain types that will be shared across all three modes of ROCI.

**Context:** You have a Rust project with CLI parsing. Now add the domain model.

**Requirements:**

1. Create `src/types/mod.rs` with the following submodules:
```
src/types/
├── mod.rs
├── agent.rs
├── application.rs
├── container.rs
└── message.rs
```

2. In `src/types/agent.rs`, define:
```rust
use serde::{Deserialize, Serialize};
use std::net::IpAddr;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentId(pub String);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum AgentStatus {
    Pending,
    Approved,
    Rejected,
    Disconnected,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Agent {
    pub id: AgentId,
    pub hostname: String,
    pub ip_address: IpAddr,
    pub status: AgentStatus,
    pub volume_base: String,
    pub last_seen: Option<chrono::DateTime<chrono::Utc>>,
    pub certificate_fingerprint: Option<String>,
}
```

3. In `src/types/container.rs`, define:
```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContainerId(pub String);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ContainerState {
    Running,
    Stopped,
    Restarting,
    Exited { code: i32 },
    Paused,
    Dead,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Container {
    pub id: ContainerId,
    pub name: String,
    pub image: String,
    pub state: ContainerState,
    pub compose_project: Option<String>,
    pub labels: std::collections::HashMap<String, String>,
}
```

4. In `src/types/application.rs`, define:
```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApplicationUri(pub String);

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum ManagementState {
    Unmanaged,
    Managed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Application {
    pub uri: ApplicationUri,
    pub name: String,
    pub state: ManagementState,
    pub agent_id: AgentId,
    pub containers: Vec<ContainerId>,
}
```

5. In `src/types/message.rs`, define the WebSocket message types:
```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum AgentMessage {
    Heartbeat { containers: Vec<Container> },
    DeployResult { app_id: String, success: bool, error: Option<String> },
    LogStream { container_id: String, line: String },
    RegistrationRequest { hostname: String, ip_address: IpAddr, volume_base: String, totp: Option<String> },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ServerMessage {
    Deploy { app_id: String, compose_yml: String, secrets: Vec<SecretRef> },
    Stop { app_id: String },
    Start { app_id: String },
    Delete { app_id: String },
    StreamLogs { container_id: String },
    RegistrationApproved { agent_id: AgentId, certificate: String },
    RegistrationPending,
    RegistrationRejected { reason: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SecretRef {
    pub name: String,
    pub value: String,
}
```

6. Add `chrono = { version = "0.4", features = ["serde"] }` to Cargo.toml.

7. Update `src/lib.rs` to export the types module.

**Verification:**
- `cargo build` compiles successfully
- All types can be serialized/deserialized to JSON
- Write a simple test in `src/types/mod.rs` that round-trips an `AgentMessage::Heartbeat`
````

---

### Step 1.3: Volume Path Validation

````text
Building on the previous steps, implement the volume path validation logic as specified in the PRD.

**Context:** ROCI agents have a `--volume-base` path. All volume mounts must be under this base path and must not include sensitive system directories.

**Requirements:**

1. Create `src/security/mod.rs` and `src/security/volume.rs`:
```
src/security/
├── mod.rs
└── volume.rs
```

2. In `src/security/volume.rs`, implement:

```rust
use std::path::{Path, PathBuf};
use crate::error::RociError;

/// Paths that are always denied regardless of allowed_base
const DENY_LIST: &[&str] = &[
    "/bin", "/boot", "/dev", "/etc", "/lib", "/lib32", "/lib64",
    "/libx32", "/proc", "/root", "/run", "/sbin", "/sys", "/usr",
    "/var/run", "/var/lock",
];

pub struct VolumeValidator {
    allowed_base: PathBuf,
}

impl VolumeValidator {
    pub fn new(allowed_base: impl Into<PathBuf>) -> Result<Self, RociError>;

    /// Validate that a path is safe to use as a volume mount.
    /// Returns the canonicalized path if valid.
    pub fn validate(&self, path: impl AsRef<Path>) -> Result<PathBuf, RociError>;

    /// Validate and create the directory if it doesn't exist.
    pub fn validate_and_create(&self, path: impl AsRef<Path>) -> Result<PathBuf, RociError>;
}
```

3. Implement the validation logic:
   - Check if the path is under `allowed_base` (after canonicalization)
   - Check if the path matches or is under any deny list entry
   - Resolve symlinks and re-validate the real path
   - Create directories with mode 0755 if requested

4. Add comprehensive error types to `RociError`:
```rust
#[error("Path '{path}' is not under allowed base '{base}'")]
PathNotAllowed { path: String, base: String },

#[error("Path '{0}' is in the system deny list")]
PathDenied(String),

#[error("Path '{0}' contains a symlink that escapes the allowed base")]
SymlinkEscape(String),
```

5. Write unit tests for:
   - Valid paths under allowed_base
   - Paths outside allowed_base (should fail)
   - Paths in deny list (should fail)
   - Symlink escape attempts (should fail)
   - Path creation with correct permissions

**Verification:**
- `cargo test` passes all volume validation tests
- The validator correctly rejects `/etc/passwd` even if `allowed_base` is `/`
- The validator handles relative paths by canonicalizing them
````

---

### Step 1.4: Docker Client Wrapper

````text
````Building on the previous steps, create a wrapper around the bollard crate for Docker API interactions.

**Context:** ROCI needs to interact with Docker to list containers, manage compose stacks, and handle secrets.

**Requirements:**

1. Add to Cargo.toml:
```toml
bollard = "0.18"
```

2. Create `src/docker/mod.rs` and submodules:
```
src/docker/
├── mod.rs
├── client.rs
├── containers.rs
└── compose.rs
```

3. In `src/docker/client.rs`, create a Docker client wrapper:
```rust
use bollard::Docker;
use crate::error::RociError;

pub struct DockerClient {
    inner: Docker,
}

impl DockerClient {
    /// Connect to Docker via the Unix socket
    pub async fn connect() -> Result<Self, RociError>;

    /// Check if Docker is available and responsive
    pub async fn ping(&self) -> Result<(), RociError>;

    /// Get Docker version info
    pub async fn version(&self) -> Result<DockerVersion, RociError>;
}

pub struct DockerVersion {
    pub version: String,
    pub api_version: String,
}
```

4. In `src/docker/containers.rs`, implement container operations:
```rust
use crate::types::container::{Container, ContainerState};

impl DockerClient {
    /// List all containers (running and stopped)
    pub async fn list_containers(&self) -> Result<Vec<Container>, RociError>;

    /// Get a single container by ID
    pub async fn get_container(&self, id: &str) -> Result<Container, RociError>;

    /// Start a container
    pub async fn start_container(&self, id: &str) -> Result<(), RociError>;

    /// Stop a container
    pub async fn stop_container(&self, id: &str) -> Result<(), RociError>;

    /// Stream logs from a container
    pub async fn stream_logs(&self, id: &str) -> Result<impl Stream<Item = String>, RociError>;
}
```

5. Convert bollard container states to our `ContainerState` enum.

6. Extract the `com.docker.compose.project` label to identify compose projects.

7. Add `futures = "0.3"` for Stream support.

**Verification:**
- `cargo build` compiles successfully
- If Docker is available, write an integration test that:
  - Connects to Docker
  - Lists containers
  - Verifies the response structure
````````

---

### Step 1.5: Docker Compose Integration

````text
Building on the Docker client, add support for docker compose operations.

**Context:** ROCI deploys applications using docker compose. The compose.yml is piped to stdin, never stored on disk.

**Requirements:**

1. In `src/docker/compose.rs`, implement compose operations:
```rust
use std::process::Stdio;
use tokio::process::Command;
use tokio::io::AsyncWriteExt;

pub struct ComposeManager {
    docker_client: DockerClient,
}

impl ComposeManager {
    pub fn new(docker_client: DockerClient) -> Self;

    /// Deploy a compose stack by piping the YAML to docker compose stdin
    /// Uses: docker compose --file - up -d
    pub async fn deploy(&self, compose_yml: &str, project_name: &str) -> Result<ComposeResult, RociError>;

    /// Stop all services in a compose project
    pub async fn stop(&self, project_name: &str) -> Result<(), RociError>;

    /// Start all services in a compose project
    pub async fn start(&self, project_name: &str) -> Result<(), RociError>;

    /// Restart all services in a compose project
    pub async fn restart(&self, project_name: &str) -> Result<(), RociError>;

    /// Remove a compose project (docker compose down)
    /// Note: Does NOT use -v flag to preserve volumes per PRD
    pub async fn down(&self, project_name: &str) -> Result<(), RociError>;

    /// Remove a compose project including volumes (requires confirmation)
    pub async fn down_with_volumes(&self, project_name: &str) -> Result<(), RociError>;
}

pub struct ComposeResult {
    pub success: bool,
    pub stdout: String,
    pub stderr: String,
}
```

2. Implement the `deploy` method using tokio::process::Command:
```rust
async fn deploy(&self, compose_yml: &str, project_name: &str) -> Result<ComposeResult, RociError> {
    let mut child = Command::new("docker")
        .args(["compose", "--project-name", project_name, "--file", "-", "up", "-d"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;

    if let Some(mut stdin) = child.stdin.take() {
        stdin.write_all(compose_yml.as_bytes()).await?;
    }

    let output = child.wait_with_output().await?;
    // ... handle result
}
```

3. Add appropriate error handling for:
   - Docker not installed
   - Docker compose not available
   - Invalid YAML
   - Deployment failures

4. Add error variants to `RociError`:
```rust
#[error("Docker compose command failed: {stderr}")]
ComposeError { stdout: String, stderr: String },

#[error("Docker compose is not available")]
ComposeNotFound,
```

**Verification:**
- `cargo build` compiles successfully
- Write a test that validates compose YAML is correctly piped to the command
- Integration test (if Docker available) that deploys a simple nginx container
````

---

## Phase 2: Bootstrap Mode

### Step 2.1: Bootstrap Web Server Setup

````text
Building on the foundation, implement the bootstrap mode web server using Actix Web.

**Context:** Bootstrap mode runs a web wizard that helps users set up the ROCI stack. It runs on a user-specified port (default 8888).

**Requirements:**

1. Add to Cargo.toml:
```toml
actix-web = "4"
actix-files = "0.6"
askama = { version = "0.12", features = ["with-actix-web"] }
askama_actix = "0.14"
```

2. Create the bootstrap module structure:
```
src/bootstrap/
├── mod.rs
├── server.rs
├── handlers.rs
└── templates/
```

3. Create `templates/` directory at project root for Askama templates:
```
templates/
├── bootstrap/
│   ├── base.html
│   ├── index.html
│   ├── step1_domain.html
│   ├── step2_admin.html
│   ├── step3_totp.html
│   ├── step4_deploy.html
│   └── step5_complete.html
```

4. In `src/bootstrap/server.rs`:
```rust
use actix_web::{web, App, HttpServer};
use crate::config::BootstrapConfig;

pub async fn run_bootstrap(config: BootstrapConfig) -> Result<(), RociError> {
    HttpServer::new(|| {
        App::new()
            .route("/", web::get().to(handlers::index))
            .route("/step/1", web::get().to(handlers::step1))
            .route("/step/1", web::post().to(handlers::step1_submit))
            // ... more routes
    })
    .bind(("0.0.0.0", config.port))?
    .run()
    .await?;
    Ok(())
}
```

5. In `templates/bootstrap/base.html`, create the base template with:
   - Minimal CSS for a clean setup wizard
   - HTMX script include
   - Header with ROCI logo/title
   - Content block for step content
   - Progress indicator showing current step

6. In `src/bootstrap/handlers.rs`, implement the index handler:
```rust
use askama::Template;
use actix_web::HttpResponse;

#[derive(Template)]
#[template(path = "bootstrap/index.html")]
struct IndexTemplate;

pub async fn index() -> HttpResponse {
    let template = IndexTemplate;
    HttpResponse::Ok().body(template.render().unwrap())
}
```

7. Update `src/main.rs` to call `run_bootstrap()` when bootstrap subcommand is used.

**Verification:**
- `cargo build` compiles successfully
- `cargo run -- bootstrap` starts a web server on port 8888
- Visiting http://localhost:8888 shows the index page
- The page has basic styling and shows "ROCI Setup"
````

---

### Step 2.2: Bootstrap Wizard Steps 1-3 (Configuration)

````text
Building on the bootstrap server, implement the first three wizard steps for collecting configuration.

**Context:** The wizard collects: (1) Domain/IP, (2) Admin credentials, (3) TOTP setup.

**Requirements:**

1. Create `src/bootstrap/state.rs` to hold wizard state:
```rust
use std::sync::Mutex;
use tokio::sync::RwLock;

pub struct WizardState {
    pub domain: Option<String>,
    pub admin_username: Option<String>,
    pub admin_password: Option<String>,
    pub totp_secret: Option<String>,
    pub totp_confirmed: bool,
}

impl Default for WizardState {
    fn default() -> Self {
        Self {
            domain: None,
            admin_username: None,
            admin_password: None,
            totp_secret: None,
            totp_confirmed: false,
        }
    }
}
```

2. Add to Cargo.toml:
```toml
totp-rs = { version = "5", features = ["qr", "gen_secret"] }
```

3. Implement Step 1 (Domain):
   - Template with form field for domain/IP
   - Validation: must be valid domain or IP address
   - HTMX form submission to `/step/1`
   - On success, redirect to Step 2

4. Implement Step 2 (Admin Credentials):
   - Template with username and password fields
   - Password confirmation field
   - Validation: username min 3 chars, password min 12 chars
   - HTMX form submission
   - On success, redirect to Step 3

5. Implement Step 3 (TOTP Setup):
   - Generate TOTP secret using totp-rs
   - Display QR code for authenticator apps
   - Input field for confirmation code
   - Validate the entered code matches
   - On success, redirect to Step 4

6. Create handler functions in `src/bootstrap/handlers.rs`:
```rust
#[derive(Deserialize)]
pub struct DomainForm {
    domain: String,
}

pub async fn step1_submit(
    form: web::Form<DomainForm>,
    state: web::Data<RwLock<WizardState>>,
) -> HttpResponse {
    // Validate domain
    // Store in state
    // Return HTMX redirect
}
```

7. Wire up shared state in the App:
```rust
let state = web::Data::new(RwLock::new(WizardState::default()));
App::new()
    .app_data(state.clone())
    // ... routes
```

**Verification:**
- All three steps render correctly
- Form validation works (shows errors for invalid input)
- TOTP QR code is displayed and scannable
- TOTP confirmation code is validated correctly
- State persists between steps
````

---

### Step 2.3: Bootstrap Stack Deployment

````text
Building on the wizard steps, implement the actual deployment of the ROCI stack (PostgreSQL, Infisical, ROCI server).

**Context:** Step 4 deploys the stack. Step 5 shows recovery credentials.

**Requirements:**

1. Create `src/bootstrap/stack.rs` with the hardcoded compose configuration:
```rust
pub fn generate_compose_yml(domain: &str, db_password: &str, infisical_key: &str) -> String {
    format!(r#"
version: "3.8"
services:
  postgres:
    image: postgres:17
    environment:
      POSTGRES_DB: roci
      POSTGRES_USER: roci
      POSTGRES_PASSWORD: {db_password}
    volumes:
      - postgres_data:/var/lib/postgresql/data
    healthcheck:
      test: ["CMD", "pg_isready", "-U", "roci"]
      interval: 10s
      timeout: 5s
      retries: 5

  infisical:
    image: infisical/infisical:latest
    environment:
      # ... infisical config
    depends_on:
      postgres:
        condition: service_healthy
    ports:
      - "8443:8443"

  roci-server:
    image: ghcr.io/a8n-tools/roci:latest
    command: ["server"]
    environment:
      ROCI_DATABASE_URL: postgres://roci:{db_password}@postgres/roci
      ROCI_INFISICAL_URL: http://infisical:8443
    depends_on:
      - infisical
    ports:
      - "8080:8080"

volumes:
  postgres_data:
"#, db_password = db_password)
}
```

2. Create `src/bootstrap/deploy.rs`:
```rust
use crate::docker::compose::ComposeManager;

pub struct StackDeployer {
    compose_manager: ComposeManager,
}

impl StackDeployer {
    /// Deploy the complete ROCI stack
    pub async fn deploy(&self, config: &DeployConfig) -> Result<DeployResult, RociError>;

    /// Wait for all services to be healthy
    pub async fn wait_for_healthy(&self, timeout: Duration) -> Result<(), RociError>;

    /// Create the initial Infisical admin user
    pub async fn create_admin_user(&self, username: &str, password: &str, totp_secret: &str) -> Result<(), RociError>;
}

pub struct DeployConfig {
    pub domain: String,
    pub admin_username: String,
    pub admin_password: String,
    pub totp_secret: String,
}

pub struct DeployResult {
    pub infisical_client_id: String,
    pub infisical_client_secret: String,
}
```

3. Implement Step 4 handler:
   - Show deployment progress (HTMX polling or SSE)
   - Generate secure random passwords for DB
   - Call StackDeployer::deploy()
   - Handle errors gracefully with rollback option

4. Implement Step 5 (Recovery Credentials):
   - Display Infisical Client ID and Client Secret
   - Large, clear text for copying
   - Checkbox: "I have saved these credentials"
   - Text input requiring "I HAVE SAVED THIS"
   - Only enable "Complete" button when both are done

5. Add to Cargo.toml:
```toml
rand = "0.8"
base64 = "0.22"
```

6. Generate secure random strings for passwords:
```rust
fn generate_secure_password(length: usize) -> String {
    use rand::Rng;
    const CHARSET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789!@#$%^&*";
    // ...
}
```

**Verification:**
- Step 4 shows deployment progress
- Stack deploys successfully (or shows clear error)
- Step 5 displays recovery credentials
- Confirmation flow works correctly
- Bootstrap exits after confirmation
````

---

## Phase 3: Server Mode

### Step 3.1: Server Web Framework Setup

````text
Building on the foundation, implement the server mode web framework with separate API and Web UI scopes.

**Context:** Server mode provides both a JSON API (`/api/v1/*`) and HTML web UI (`/*`). Both share the same Actix Web binary.

**Requirements:**

1. Create the server module structure:
```
src/server/
├── mod.rs
├── server.rs
├── api/
│   ├── mod.rs
│   └── health.rs
├── web/
│   ├── mod.rs
│   └── dashboard.rs
├── middleware/
│   ├── mod.rs
│   └── auth.rs
└── state.rs
```

2. Create `templates/server/` for web UI templates:
```
templates/server/
├── base.html
├── dashboard.html
├── login.html
└── components/
    ├── navbar.html
    └── sidebar.html
```

3. In `src/server/state.rs`, create shared server state:
```rust
use std::sync::Arc;
use tokio::sync::RwLock;

pub struct AppState {
    pub db: sqlx::PgPool,
    pub docker: DockerClient,
    pub agents: RwLock<HashMap<AgentId, ConnectedAgent>>,
}

pub struct ConnectedAgent {
    pub agent: Agent,
    pub sender: mpsc::Sender<ServerMessage>,
}
```

4. In `src/server/server.rs`, set up the server:
```rust
use actix_web::{web, App, HttpServer, middleware};

pub async fn run_server(config: ServerConfig) -> Result<(), RociError> {
    let state = web::Data::new(AppState::new().await?);

    HttpServer::new(move || {
        App::new()
            .app_data(state.clone())
            .wrap(middleware::Logger::default())
            // API routes - JSON responses
            .service(
                web::scope("/api/v1")
                    .route("/health", web::get().to(api::health::check))
            )
            // Web routes - HTML responses
            .service(
                web::scope("")
                    .route("/", web::get().to(web::dashboard::index))
                    .route("/login", web::get().to(web::dashboard::login))
            )
    })
    .bind(("0.0.0.0", config.port))?
    .run()
    .await?;
    Ok(())
}
```

5. Implement the health check endpoint:
```rust
// src/server/api/health.rs
use actix_web::{web, HttpResponse};
use serde::Serialize;

#[derive(Serialize)]
struct HealthResponse {
    status: &'static str,
    version: &'static str,
}

pub async fn check() -> HttpResponse {
    HttpResponse::Ok().json(HealthResponse {
        status: "ok",
        version: env!("CARGO_PKG_VERSION"),
    })
}
```

6. Create a basic dashboard template with placeholder content.

7. Update `src/main.rs` to call `run_server()` for the server subcommand.

**Verification:**
- `cargo run -- server` starts on port 8080
- GET /api/v1/health returns JSON `{"status": "ok", "version": "0.1.0"}`
- GET / returns the dashboard HTML
- Logging middleware shows request logs
````

---

### Step 3.2: Database Setup with SQLx

````text
Building on the server setup, add PostgreSQL database integration using SQLx.

**Context:** ROCI stores agent state and sessions in PostgreSQL. Infisical uses the same database.

**Requirements:**

1. Add to Cargo.toml:
```toml
sqlx = { version = "0.8", features = ["runtime-tokio", "postgres", "chrono", "uuid"] }
uuid = { version = "1", features = ["v4", "serde"] }
```

2. Create `migrations/` directory at project root with initial migration:
```
migrations/
└── 20240101000000_initial.sql
```

3. Write the initial migration in `migrations/20240101000000_initial.sql`:
```sql
-- Agents table
CREATE TABLE agents (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    hostname VARCHAR(255) NOT NULL,
    ip_address INET NOT NULL,
    status VARCHAR(50) NOT NULL DEFAULT 'pending',
    volume_base VARCHAR(1024) NOT NULL,
    certificate_fingerprint VARCHAR(128),
    last_seen TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- Agent approval policies
CREATE TABLE approval_policies (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    name VARCHAR(255) NOT NULL,
    priority INT NOT NULL DEFAULT 0,
    match_type VARCHAR(50) NOT NULL,
    match_value TEXT NOT NULL,
    action VARCHAR(50) NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- Sessions (for web UI)
CREATE TABLE sessions (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id VARCHAR(255) NOT NULL,
    token_hash VARCHAR(128) NOT NULL,
    expires_at TIMESTAMPTZ NOT NULL,
    created_at TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- Create indexes
CREATE INDEX idx_agents_status ON agents(status);
CREATE INDEX idx_sessions_token ON sessions(token_hash);
CREATE INDEX idx_sessions_expires ON sessions(expires_at);
```

4. Create `src/db/mod.rs` with database operations:
```rust
use sqlx::PgPool;

pub async fn connect(database_url: &str) -> Result<PgPool, RociError> {
    PgPool::connect(database_url).await.map_err(|e| RociError::Database(e.to_string()))
}

pub async fn run_migrations(pool: &PgPool) -> Result<(), RociError> {
    sqlx::migrate!("./migrations")
        .run(pool)
        .await
        .map_err(|e| RociError::Database(e.to_string()))
}
```

5. Create `src/db/agents.rs` with agent CRUD operations:
```rust
pub struct AgentRepository {
    pool: PgPool,
}

impl AgentRepository {
    pub async fn create(&self, agent: &Agent) -> Result<Agent, RociError>;
    pub async fn find_by_id(&self, id: &Uuid) -> Result<Option<Agent>, RociError>;
    pub async fn list(&self) -> Result<Vec<Agent>, RociError>;
    pub async fn update_status(&self, id: &Uuid, status: AgentStatus) -> Result<(), RociError>;
    pub async fn update_last_seen(&self, id: &Uuid) -> Result<(), RociError>;
}
```

6. Update `ServerConfig` to include database URL:
```rust
pub struct ServerConfig {
    pub port: u16,
    pub database_url: String,
}
```

7. Add `DATABASE_URL` environment variable support and CLI argument.

**Verification:**
- `cargo build` compiles with SQLx
- `cargo sqlx prepare` generates query metadata
- Server connects to PostgreSQL on startup
- Migrations run automatically
````

---

### Step 3.3: WebSocket Infrastructure for Agents

````text
Building on the server, implement WebSocket support for agent connections.

**Context:** Agents connect to the server via WebSocket at `/ws/agent`. The connection is bidirectional and persistent.

**Requirements:**

1. Add to Cargo.toml:
```toml
actix-ws = "0.3"
tokio-stream = "0.1"
```

2. Create `src/server/ws/mod.rs`:
```
src/server/ws/
├── mod.rs
├── handler.rs
└── session.rs
```

3. In `src/server/ws/session.rs`, create the WebSocket session:
```rust
use actix_ws::{Message, Session};
use tokio::sync::mpsc;

pub struct AgentSession {
    agent_id: Option<AgentId>,
    session: Session,
    msg_stream: actix_ws::MessageStream,
    server_rx: mpsc::Receiver<ServerMessage>,
}

impl AgentSession {
    pub async fn run(mut self) {
        loop {
            tokio::select! {
                // Messages from the agent
                Some(msg) = self.msg_stream.next() => {
                    self.handle_agent_message(msg).await;
                }
                // Messages to send to the agent
                Some(server_msg) = self.server_rx.recv() => {
                    self.send_to_agent(server_msg).await;
                }
            }
        }
    }

    async fn handle_agent_message(&mut self, msg: Message) {
        match msg {
            Message::Text(text) => {
                if let Ok(agent_msg) = serde_json::from_str::<AgentMessage>(&text) {
                    self.process_agent_message(agent_msg).await;
                }
            }
            Message::Ping(data) => {
                self.session.pong(&data).await.ok();
            }
            Message::Close(_) => {
                // Handle disconnect
            }
            _ => {}
        }
    }
}
```

4. In `src/server/ws/handler.rs`, create the WebSocket upgrade handler:
```rust
use actix_web::{web, HttpRequest, HttpResponse};
use actix_ws::handle;

pub async fn agent_ws(
    req: HttpRequest,
    stream: web::Payload,
    state: web::Data<AppState>,
) -> Result<HttpResponse, actix_web::Error> {
    let (response, session, msg_stream) = handle(&req, stream)?;

    let (tx, rx) = mpsc::channel(32);

    let agent_session = AgentSession::new(session, msg_stream, rx, state.clone());

    // Spawn the session handler
    tokio::spawn(agent_session.run());

    Ok(response)
}
```

5. Add the WebSocket route to the server:
```rust
.route("/ws/agent", web::get().to(ws::handler::agent_ws))
```

6. Implement agent registration handling:
   - When an agent connects, it sends `RegistrationRequest`
   - Server evaluates approval policies
   - Server responds with `RegistrationApproved`, `RegistrationPending`, or `RegistrationRejected`

7. Store connected agents in `AppState::agents`:
```rust
// On successful registration
let connected = ConnectedAgent { agent, sender: tx };
state.agents.write().await.insert(agent_id.clone(), connected);
```

**Verification:**
- Server accepts WebSocket connections at `/ws/agent`
- Messages are properly serialized/deserialized
- Agent sessions are tracked in state
- Disconnections are handled gracefully
````

---

### Step 3.4: Agent Approval Policies

````text
Building on WebSocket infrastructure, implement the policy-based agent approval system.

**Context:** Instead of join tokens, agents are approved based on configurable policies (CIDR, TOTP, DNS, etc.).

**Requirements:**

1. Create `src/server/policies/mod.rs`:
```
src/server/policies/
├── mod.rs
├── matcher.rs
└── evaluator.rs
```

2. Define policy types in `src/types/policy.rs`:
```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum PolicyMatchType {
    Cidr(String),           // e.g., "192.168.1.0/24"
    ReverseDns(String),     // e.g., "*.internal.corp.com"
    Totp,                   // TOTP code is valid
    TimeWindow { seconds: u64 }, // Within N seconds of policy creation
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum PolicyAction {
    Approve,
    Reject,
    Pending,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ApprovalPolicy {
    pub id: Uuid,
    pub name: String,
    pub priority: i32,
    pub match_type: PolicyMatchType,
    pub action: PolicyAction,
}
```

3. In `src/server/policies/matcher.rs`, implement matching logic:
```rust
use std::net::IpAddr;
use ipnet::IpNet;

pub fn matches_cidr(ip: IpAddr, cidr: &str) -> bool {
    if let Ok(network) = cidr.parse::<IpNet>() {
        network.contains(&ip)
    } else {
        false
    }
}

pub fn matches_reverse_dns(ip: IpAddr, pattern: &str) -> bool {
    // Perform reverse DNS lookup
    // Match against pattern (supports wildcards)
}

pub fn validate_totp(secret: &str, code: &str) -> bool {
    // Validate TOTP code against server's current TOTP
}
```

4. Add to Cargo.toml:
```toml
ipnet = "2"
trust-dns-resolver = "0.23"
```

5. In `src/server/policies/evaluator.rs`:
```rust
pub struct PolicyEvaluator {
    policies: Vec<ApprovalPolicy>,
}

impl PolicyEvaluator {
    /// Evaluate an agent against all policies
    /// Returns the action from the first matching policy
    pub async fn evaluate(&self, request: &RegistrationRequest) -> PolicyAction {
        for policy in &self.policies {
            if self.matches(&policy.match_type, request).await {
                return policy.action.clone();
            }
        }
        PolicyAction::Pending // Default fallback
    }
}
```

6. Create `src/db/policies.rs` for policy CRUD:
```rust
pub struct PolicyRepository {
    pool: PgPool,
}

impl PolicyRepository {
    pub async fn list_ordered(&self) -> Result<Vec<ApprovalPolicy>, RociError>;
    pub async fn create(&self, policy: &ApprovalPolicy) -> Result<ApprovalPolicy, RociError>;
    pub async fn delete(&self, id: &Uuid) -> Result<(), RociError>;
    pub async fn update_priority(&self, id: &Uuid, priority: i32) -> Result<(), RociError>;
}
```

7. Integrate policy evaluation into agent registration flow.

**Verification:**
- CIDR matching works correctly
- Policies are evaluated in priority order
- First match wins (later policies not checked)
- Default fallback is "pending"
- TOTP validation works
````

---

### Step 3.5: API Endpoints for Agents and Applications

````text
Building on the server infrastructure, implement REST API endpoints for managing agents and applications.

**Context:** The API at `/api/v1/*` provides JSON endpoints for programmatic access.

**Requirements:**

1. Create API endpoint files:
```
src/server/api/
├── mod.rs
├── health.rs
├── agents.rs
├── applications.rs
└── policies.rs
```

2. In `src/server/api/agents.rs`:
```rust
use actix_web::{web, HttpResponse};

/// GET /api/v1/agents - List all agents
pub async fn list(state: web::Data<AppState>) -> HttpResponse {
    let agents = state.agent_repo.list().await.unwrap();
    HttpResponse::Ok().json(agents)
}

/// GET /api/v1/agents/{id} - Get agent by ID
pub async fn get(
    path: web::Path<Uuid>,
    state: web::Data<AppState>,
) -> HttpResponse {
    match state.agent_repo.find_by_id(&path).await {
        Ok(Some(agent)) => HttpResponse::Ok().json(agent),
        Ok(None) => HttpResponse::NotFound().finish(),
        Err(e) => HttpResponse::InternalServerError().json(e.to_string()),
    }
}

/// POST /api/v1/agents/{id}/approve - Approve a pending agent
pub async fn approve(path: web::Path<Uuid>, state: web::Data<AppState>) -> HttpResponse;

/// POST /api/v1/agents/{id}/reject - Reject a pending agent
pub async fn reject(path: web::Path<Uuid>, state: web::Data<AppState>) -> HttpResponse;

/// DELETE /api/v1/agents/{id} - Remove an agent
pub async fn delete(path: web::Path<Uuid>, state: web::Data<AppState>) -> HttpResponse;
```

3. In `src/server/api/applications.rs`:
```rust
/// GET /api/v1/applications - List all applications
pub async fn list(state: web::Data<AppState>) -> HttpResponse;

/// GET /api/v1/applications/{uri} - Get application by URI
pub async fn get(path: web::Path<String>, state: web::Data<AppState>) -> HttpResponse;

/// POST /api/v1/applications - Create/deploy a new application
pub async fn create(
    body: web::Json<CreateApplicationRequest>,
    state: web::Data<AppState>,
) -> HttpResponse;

/// POST /api/v1/applications/{uri}/deploy - Deploy an application
pub async fn deploy(path: web::Path<String>, state: web::Data<AppState>) -> HttpResponse;

/// POST /api/v1/applications/{uri}/stop - Stop an application
pub async fn stop(path: web::Path<String>, state: web::Data<AppState>) -> HttpResponse;

/// POST /api/v1/applications/{uri}/start - Start an application
pub async fn start(path: web::Path<String>, state: web::Data<AppState>) -> HttpResponse;

/// DELETE /api/v1/applications/{uri} - Delete an application
pub async fn delete(
    path: web::Path<String>,
    body: web::Json<DeleteConfirmation>,
    state: web::Data<AppState>,
) -> HttpResponse;

#[derive(Deserialize)]
pub struct DeleteConfirmation {
    pub confirm_name: String, // Must match application name
}
```

4. Register all routes in `src/server/api/mod.rs`:
```rust
pub fn configure(cfg: &mut web::ServiceConfig) {
    cfg.service(
        web::scope("/api/v1")
            .route("/health", web::get().to(health::check))
            .service(
                web::scope("/agents")
                    .route("", web::get().to(agents::list))
                    .route("/{id}", web::get().to(agents::get))
                    .route("/{id}/approve", web::post().to(agents::approve))
                    .route("/{id}/reject", web::post().to(agents::reject))
            )
            .service(
                web::scope("/applications")
                    .route("", web::get().to(applications::list))
                    .route("", web::post().to(applications::create))
                    // ... more routes
            )
    );
}
```

5. Add proper error responses with consistent JSON format:
```rust
#[derive(Serialize)]
struct ApiError {
    error: String,
    code: String,
}
```

**Verification:**
- All endpoints return proper JSON
- Error responses have consistent format
- Status codes are appropriate (200, 201, 404, 400, 500)
- Endpoints are properly authenticated (placeholder for now)
````

---

### Step 3.6: Web UI Pages

````text
Building on the API, implement the web UI pages using Askama and HTMX.

**Context:** The web UI provides a user-friendly interface for managing ROCI.

**Requirements:**

1. Create additional templates:
```
templates/server/
├── base.html
├── dashboard.html
├── agents/
│   ├── list.html
│   ├── detail.html
│   └── pending.html
├── applications/
│   ├── list.html
│   ├── detail.html
│   ├── new.html
│   └── edit.html
├── containers/
│   ├── list.html
│   └── import.html
├── settings/
│   └── policies.html
└── components/
    ├── navbar.html
    ├── sidebar.html
    ├── agent_card.html
    ├── container_status.html
    └── health_badge.html
```

2. In `templates/server/base.html`, create the main layout:
```html
<!DOCTYPE html>
<html>
<head>
    <title>{% block title %}ROCI{% endblock %}</title>
    <script src="https://unpkg.com/htmx.org@1.9"></script>
    <style>/* Minimal CSS */</style>
</head>
<body>
    {% include "components/navbar.html" %}
    <div class="container">
        {% include "components/sidebar.html" %}
        <main>{% block content %}{% endblock %}</main>
    </div>
</body>
</html>
```

3. Create web handlers in `src/server/web/`:
```rust
// src/server/web/dashboard.rs
#[derive(Template)]
#[template(path = "server/dashboard.html")]
struct DashboardTemplate {
    agents: Vec<Agent>,
    applications: Vec<Application>,
    pending_count: usize,
}

pub async fn index(state: web::Data<AppState>) -> HttpResponse {
    let agents = state.agent_repo.list().await.unwrap();
    let pending_count = agents.iter().filter(|a| matches!(a.status, AgentStatus::Pending)).count();
    // ...
}
```

4. In `src/server/web/agents.rs`:
```rust
pub async fn list(state: web::Data<AppState>) -> HttpResponse;
pub async fn detail(path: web::Path<Uuid>, state: web::Data<AppState>) -> HttpResponse;
pub async fn pending(state: web::Data<AppState>) -> HttpResponse;

// HTMX partial for approving agent
pub async fn approve_htmx(path: web::Path<Uuid>, state: web::Data<AppState>) -> HttpResponse {
    // Approve agent, return updated partial
}
```

5. Use HTMX for dynamic updates:
```html
<!-- agents/pending.html -->
<div id="pending-agents">
{% for agent in pending_agents %}
    <div class="agent-card" id="agent-{{ agent.id }}">
        <span>{{ agent.hostname }}</span>
        <button hx-post="/agents/{{ agent.id }}/approve"
                hx-target="#agent-{{ agent.id }}"
                hx-swap="outerHTML">
            Approve
        </button>
    </div>
{% endfor %}
</div>
```

6. Implement container status badges with appropriate colors:
```html
{% match container.state %}
    {% when ContainerState::Running %}
        <span class="badge green">Running</span>
    {% when ContainerState::Restarting %}
        <span class="badge red">Unhealthy: restarting</span>
    {% when ContainerState::Exited with { code } %}
        <span class="badge yellow">Exited ({{ code }})</span>
{% endmatch %}
```

**Verification:**
- All pages render correctly
- Navigation works between pages
- HTMX interactions work (approve, refresh, etc.)
- Container status badges show correct colors
````

---

## Phase 4: Agent Mode

### Step 4.1: Agent Core and Docker Discovery

````text
Building on the foundation, implement the agent mode core functionality including Docker discovery.

**Context:** Agents run on Docker hosts, connect to the server, and manage local containers.

**Requirements:**

1. Create the agent module structure:
```
src/agent/
├── mod.rs
├── agent.rs
├── discovery.rs
├── connection.rs
└── executor.rs
```

2. In `src/agent/discovery.rs`, implement container discovery:
```rust
use crate::docker::DockerClient;
use crate::types::container::Container;

pub struct ContainerDiscovery {
    docker: DockerClient,
}

impl ContainerDiscovery {
    /// Discover all existing containers on this host
    pub async fn discover_all(&self) -> Result<DiscoveryResult, RociError>;

    /// Group containers by compose project
    pub fn group_by_project(containers: Vec<Container>) -> HashMap<Option<String>, Vec<Container>>;
}

pub struct DiscoveryResult {
    pub containers: Vec<Container>,
    pub networks: Vec<String>,
    pub volumes: Vec<String>,
    pub images: Vec<String>,
}
```

3. In `src/agent/agent.rs`, create the main agent struct:
```rust
use crate::config::AgentConfig;

pub struct Agent {
    config: AgentConfig,
    docker: DockerClient,
    discovery: ContainerDiscovery,
    volume_validator: VolumeValidator,
}

impl Agent {
    pub async fn new(config: AgentConfig) -> Result<Self, RociError> {
        let docker = DockerClient::connect().await?;
        let volume_validator = VolumeValidator::new(&config.volume_base)?;
        let discovery = ContainerDiscovery::new(docker.clone());

        Ok(Self { config, docker, discovery, volume_validator })
    }

    /// Start the agent
    pub async fn run(&self) -> Result<(), RociError>;

    /// Get current container state for heartbeat
    pub async fn get_state(&self) -> Result<Vec<Container>, RociError>;
}
```

4. Implement the discovery on agent startup:
```rust
pub async fn run(&self) -> Result<(), RociError> {
    // 1. Discover existing containers
    let discovered = self.discovery.discover_all().await?;
    tracing::info!("Discovered {} containers", discovered.containers.len());

    // 2. Connect to server (next step)
    // 3. Send registration request with discovered containers
    // 4. Enter main loop
}
```

5. Update `src/main.rs` to run the agent:
```rust
SubCommand::Agent(config) => {
    let agent = Agent::new(config).await?;
    agent.run().await?;
}
```

**Verification:**
- `cargo run -- agent --server http://localhost:8080 --volume-base /tmp/roci` starts
- Agent discovers existing Docker containers
- Containers are grouped by compose project
- Agent logs discovery results
````

---

### Step 4.2: Agent-Server WebSocket Connection

````text
Building on the agent core, implement the WebSocket connection to the server.

**Context:** Agents connect to the server via WebSocket and maintain a persistent connection.

**Requirements:**

1. Add to Cargo.toml:
```toml
tokio-tungstenite = { version = "0.24", features = ["rustls-tls-webpki-roots"] }
```

2. In `src/agent/connection.rs`:
```rust
use tokio_tungstenite::{connect_async, tungstenite::Message};
use futures::{SinkExt, StreamExt};
use tokio::sync::mpsc;

pub struct ServerConnection {
    server_url: String,
    tx: mpsc::Sender<AgentMessage>,
    rx: mpsc::Receiver<ServerMessage>,
}

impl ServerConnection {
    pub async fn connect(server_url: &str) -> Result<Self, RociError>;

    /// Send a message to the server
    pub async fn send(&self, msg: AgentMessage) -> Result<(), RociError>;

    /// Receive the next message from the server
    pub async fn recv(&mut self) -> Option<ServerMessage>;

    /// Run the connection loop
    pub async fn run(
        &mut self,
        mut outbound: mpsc::Receiver<AgentMessage>,
    ) -> Result<(), RociError>;
}
```

3. Implement connection with automatic reconnection:
```rust
pub async fn connect(server_url: &str) -> Result<Self, RociError> {
    let ws_url = format!("{}/ws/agent", server_url.replace("http", "ws"));

    loop {
        match connect_async(&ws_url).await {
            Ok((ws_stream, _)) => {
                tracing::info!("Connected to server");
                // ... setup channels and return
            }
            Err(e) => {
                tracing::warn!("Connection failed: {}, retrying in 5s", e);
                tokio::time::sleep(Duration::from_secs(5)).await;
            }
        }
    }
}
```

4. Implement the registration flow:
```rust
pub async fn register(&mut self, request: RegistrationRequest) -> Result<RegistrationResponse, RociError> {
    // Send registration request
    self.send(AgentMessage::RegistrationRequest(request)).await?;

    // Wait for response
    match self.recv().await {
        Some(ServerMessage::RegistrationApproved { agent_id, certificate }) => {
            Ok(RegistrationResponse::Approved { agent_id, certificate })
        }
        Some(ServerMessage::RegistrationPending) => {
            Ok(RegistrationResponse::Pending)
        }
        Some(ServerMessage::RegistrationRejected { reason }) => {
            Err(RociError::RegistrationRejected(reason))
        }
        _ => Err(RociError::UnexpectedMessage),
    }
}
```

5. Update the agent main loop to use the connection:
```rust
pub async fn run(&self) -> Result<(), RociError> {
    let discovered = self.discovery.discover_all().await?;

    let mut conn = ServerConnection::connect(&self.config.server_url).await?;

    let registration = RegistrationRequest {
        hostname: hostname::get()?.to_string_lossy().to_string(),
        ip_address: get_local_ip()?,
        volume_base: self.config.volume_base.to_string_lossy().to_string(),
        totp: self.config.totp.clone(),
    };

    match conn.register(registration).await? {
        RegistrationResponse::Approved { agent_id, .. } => {
            tracing::info!("Agent approved with ID: {}", agent_id.0);
            self.run_approved_loop(&mut conn, agent_id).await
        }
        RegistrationResponse::Pending => {
            tracing::info!("Agent pending approval, waiting...");
            self.wait_for_approval(&mut conn).await
        }
    }
}
```

6. Add `hostname = "0.3"` to Cargo.toml.

**Verification:**
- Agent connects to server WebSocket
- Registration request is sent and received
- Agent handles approved/pending/rejected responses
- Automatic reconnection works on disconnect
````

---

### Step 4.3: Agent Command Execution

````text
Building on the agent connection, implement command execution for deployments and lifecycle actions.

**Context:** Agents receive commands from the server and execute them using Docker.

**Requirements:**

1. In `src/agent/executor.rs`:
```rust
use crate::docker::compose::ComposeManager;
use crate::types::message::{ServerMessage, AgentMessage};

pub struct CommandExecutor {
    docker: DockerClient,
    compose: ComposeManager,
    volume_validator: VolumeValidator,
}

impl CommandExecutor {
    /// Execute a server command and return the result
    pub async fn execute(&self, command: ServerMessage) -> AgentMessage {
        match command {
            ServerMessage::Deploy { app_id, compose_yml, secrets } => {
                self.handle_deploy(app_id, compose_yml, secrets).await
            }
            ServerMessage::Stop { app_id } => {
                self.handle_stop(app_id).await
            }
            ServerMessage::Start { app_id } => {
                self.handle_start(app_id).await
            }
            ServerMessage::Delete { app_id } => {
                self.handle_delete(app_id).await
            }
            ServerMessage::StreamLogs { container_id } => {
                self.handle_stream_logs(container_id).await
            }
            _ => AgentMessage::Error { message: "Unknown command".to_string() }
        }
    }
}
```

2. Implement deployment handling:
```rust
async fn handle_deploy(
    &self,
    app_id: String,
    compose_yml: String,
    secrets: Vec<SecretRef>,
) -> AgentMessage {
    // 1. Validate volume paths in compose
    if let Err(e) = self.validate_volumes(&compose_yml) {
        return AgentMessage::DeployResult {
            app_id,
            success: false,
            error: Some(format!("Volume validation failed: {}", e)),
        };
    }

    // 2. Create Docker secrets
    for secret in secrets {
        if let Err(e) = self.docker.create_secret(&secret.name, &secret.value).await {
            return AgentMessage::DeployResult {
                app_id,
                success: false,
                error: Some(format!("Failed to create secret: {}", e)),
            };
        }
    }

    // 3. Deploy via compose
    match self.compose.deploy(&compose_yml, &app_id).await {
        Ok(result) if result.success => {
            AgentMessage::DeployResult { app_id, success: true, error: None }
        }
        Ok(result) => {
            AgentMessage::DeployResult {
                app_id,
                success: false,
                error: Some(result.stderr),
            }
        }
        Err(e) => {
            AgentMessage::DeployResult {
                app_id,
                success: false,
                error: Some(e.to_string()),
            }
        }
    }
}
```

3. Implement lifecycle actions:
```rust
async fn handle_stop(&self, app_id: String) -> AgentMessage {
    match self.compose.stop(&app_id).await {
        Ok(_) => AgentMessage::DeployResult { app_id, success: true, error: None },
        Err(e) => AgentMessage::DeployResult { app_id, success: false, error: Some(e.to_string()) },
    }
}

async fn handle_start(&self, app_id: String) -> AgentMessage {
    // Similar to stop
}

async fn handle_delete(&self, app_id: String) -> AgentMessage {
    // Use compose.down() - does NOT delete volumes per PRD
}
```

4. Implement log streaming:
```rust
async fn handle_stream_logs(&self, container_id: String) -> AgentMessage {
    // Start streaming logs and send LogStream messages
    // This needs to be handled differently - spawn a task
}
```

5. Update the agent main loop to process commands:
```rust
async fn run_approved_loop(
    &self,
    conn: &mut ServerConnection,
    agent_id: AgentId,
) -> Result<(), RociError> {
    let executor = CommandExecutor::new(/* ... */);
    let mut heartbeat_interval = tokio::time::interval(Duration::from_secs(30));

    loop {
        tokio::select! {
            _ = heartbeat_interval.tick() => {
                let containers = self.get_state().await?;
                conn.send(AgentMessage::Heartbeat { containers }).await?;
            }
            Some(command) = conn.recv() => {
                let result = executor.execute(command).await;
                conn.send(result).await?;
            }
        }
    }
}
```

**Verification:**
- Agent receives and executes deploy commands
- Compose is deployed via stdin piping
- Stop/Start/Delete commands work
- Results are sent back to server
- Heartbeats are sent regularly
````

---

### Step 4.4: mTLS Certificate Handling

````text
Building on the agent, implement mTLS certificate generation and usage.

**Context:** After approval, agents use mTLS for all communication. The agent generates a keypair and CSR.

**Requirements:**

1. Add to Cargo.toml:
```toml
rcgen = "0.13"
rustls = "0.23"
rustls-pemfile = "2"
webpki-roots = "0.26"
```

2. Create `src/security/tls.rs`:
```rust
use rcgen::{Certificate, CertificateParams, KeyPair, PKCS_ECDSA_P256_SHA256};

pub struct AgentCertificate {
    pub private_key: Vec<u8>,
    pub certificate: Vec<u8>,
    pub fingerprint: String,
}

/// Generate a new keypair and CSR for agent registration
pub fn generate_csr(hostname: &str) -> Result<(KeyPair, String), RociError> {
    let key_pair = KeyPair::generate_for(&PKCS_ECDSA_P256_SHA256)?;

    let mut params = CertificateParams::new(vec![hostname.to_string()])?;
    params.key_pair = Some(key_pair.clone());

    let cert = Certificate::generate_self_signed(params)?;
    let csr = cert.serialize_request_pem()?;

    Ok((key_pair, csr))
}

/// Calculate the fingerprint of a certificate
pub fn fingerprint(cert_pem: &str) -> Result<String, RociError> {
    use sha2::{Sha256, Digest};
    // Parse PEM, hash DER, return hex
}

/// Load certificate and key for mTLS connection
pub fn load_client_config(
    cert_pem: &str,
    key_pem: &str,
) -> Result<rustls::ClientConfig, RociError> {
    // Parse cert and key
    // Build rustls ClientConfig with client auth
}
```

3. Create `src/server/ca.rs` for the server-side CA:
```rust
pub struct CertificateAuthority {
    ca_cert: Certificate,
    ca_key: KeyPair,
}

impl CertificateAuthority {
    /// Initialize or load the CA
    pub fn init() -> Result<Self, RociError>;

    /// Sign an agent CSR
    pub fn sign_csr(&self, csr_pem: &str, agent_id: &AgentId) -> Result<String, RociError>;

    /// Verify an agent certificate
    pub fn verify(&self, cert_pem: &str) -> Result<AgentId, RociError>;
}
```

4. Update the registration flow:
```rust
// Agent side
pub async fn register(&mut self, request: RegistrationRequest) -> Result<RegistrationResponse, RociError> {
    let (key_pair, csr) = generate_csr(&request.hostname)?;

    let request_with_csr = RegistrationRequest {
        csr: Some(csr),
        ..request
    };

    self.send(AgentMessage::RegistrationRequest(request_with_csr)).await?;

    match self.recv().await {
        Some(ServerMessage::RegistrationApproved { agent_id, certificate }) => {
            // Save certificate and private key
            self.save_credentials(&key_pair, &certificate)?;
            Ok(RegistrationResponse::Approved { agent_id, certificate })
        }
        // ...
    }
}
```

5. Update WebSocket connection to use mTLS after approval:
```rust
pub async fn connect_mtls(
    server_url: &str,
    cert: &AgentCertificate,
) -> Result<Self, RociError> {
    let tls_config = load_client_config(&cert.certificate, &cert.private_key)?;
    // Connect with mTLS
}
```

6. Store credentials securely:
```rust
fn save_credentials(&self, key: &KeyPair, cert: &str) -> Result<(), RociError> {
    // Save to ~/.roci/ or /etc/roci/
    // Set appropriate file permissions (600 for key, 644 for cert)
}
```

**Verification:**
- Agent generates valid keypair and CSR
- Server signs CSR and returns certificate
- Agent stores credentials securely
- Subsequent connections use mTLS
- Server validates agent certificates
````

---

## Phase 5: Application Management

### Step 5.1: Git Template Repository Integration

````text
Building on the server, implement fetching and parsing image templates from Git repositories.

**Context:** Image templates are stored in a Git repository and fetched via HTTP. Templates use Nickel for configuration.

**Requirements:**

1. Add to Cargo.toml:
```toml
git2 = "0.19"
tempfile = "3"
```

2. Create `src/templates/mod.rs`:
```
src/templates/
├── mod.rs
├── repository.rs
├── parser.rs
└── cache.rs
```

3. In `src/templates/repository.rs`:
```rust
use git2::Repository;
use std::path::PathBuf;

pub struct TemplateRepository {
    url: String,
    local_path: PathBuf,
}

impl TemplateRepository {
    pub fn new(url: &str) -> Self;

    /// Clone or update the repository
    pub async fn sync(&self) -> Result<(), RociError>;

    /// List all available templates
    pub fn list_templates(&self) -> Result<Vec<TemplateInfo>, RociError>;

    /// Get a specific template file
    pub fn get_template(&self, name: &str, version: &str) -> Result<String, RociError>;
}

pub struct TemplateInfo {
    pub name: String,
    pub versions: Vec<String>,
    pub path: PathBuf,
}
```

4. Implement repository cloning/updating:
```rust
pub async fn sync(&self) -> Result<(), RociError> {
    if self.local_path.exists() {
        // Pull latest
        let repo = Repository::open(&self.local_path)?;
        let mut remote = repo.find_remote("origin")?;
        remote.fetch(&["HEAD"], None, None)?;
        // Fast-forward to origin/HEAD
    } else {
        // Clone
        Repository::clone(&self.url, &self.local_path)?;
    }
    Ok(())
}
```

5. Parse template directory structure:
```rust
pub fn list_templates(&self) -> Result<Vec<TemplateInfo>, RociError> {
    let mut templates = Vec::new();

    for entry in std::fs::read_dir(&self.local_path)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            let name = entry.file_name().to_string_lossy().to_string();
            let versions = self.find_versions(&entry.path())?;
            templates.push(TemplateInfo { name, versions, path: entry.path() });
        }
    }

    Ok(templates)
}

fn find_versions(&self, dir: &Path) -> Result<Vec<String>, RociError> {
    // Find template-v*.yml or template-v*.ncl files
    // Extract version numbers
}
```

6. Implement caching to avoid repeated Git operations:
```rust
pub struct TemplateCache {
    repo: TemplateRepository,
    last_sync: Option<Instant>,
    cache_duration: Duration,
}

impl TemplateCache {
    pub async fn get_template(&mut self, name: &str, version: &str) -> Result<String, RociError> {
        self.maybe_sync().await?;
        self.repo.get_template(name, version)
    }
}
```

**Verification:**
- Repository clones successfully
- Templates are discovered with correct versions
- Cache prevents excessive Git operations
- Template content is retrievable
````

---

### Step 5.2: Nickel Template Rendering

````text
Building on template fetching, implement Nickel template rendering for compose generation.

**Context:** Templates use Nickel for typing, contracts, and validation. Variables and secrets are injected during rendering.

**Requirements:**

1. Add to Cargo.toml:
```toml
nickel-lang-core = "0.9"
```

2. In `src/templates/parser.rs`:
```rust
use nickel_lang_core::{eval, program::Program};

pub struct NickelRenderer {
    // Cache compiled templates
    cache: HashMap<String, Program>,
}

impl NickelRenderer {
    /// Render a Nickel template with the given variables
    pub fn render(
        &mut self,
        template: &str,
        variables: &HashMap<String, String>,
        secrets: &HashMap<String, String>,
    ) -> Result<String, RociError>;

    /// Validate a template without rendering
    pub fn validate(&mut self, template: &str) -> Result<(), RociError>;
}
```

3. Implement the Nickel rendering:
```rust
pub fn render(
    &mut self,
    template: &str,
    variables: &HashMap<String, String>,
    secrets: &HashMap<String, String>,
) -> Result<String, RociError> {
    // Build the input record
    let input = build_input_record(variables, secrets);

    // Create program with template and input
    let program = format!(r#"
        let input = {} in
        {}
    "#, input, template);

    // Evaluate
    let result = eval::eval(&program)?;

    // Convert result to YAML compose format
    nickel_to_compose_yaml(&result)
}
```

4. Create conversion from Nickel output to docker-compose YAML:
```rust
fn nickel_to_compose_yaml(value: &nickel_lang_core::term::Term) -> Result<String, RociError> {
    // Convert Nickel term to serde_yaml::Value
    // Serialize to YAML string
}
```

5. Handle Nickel errors with useful messages:
```rust
impl From<nickel_lang_core::error::Error> for RociError {
    fn from(e: nickel_lang_core::error::Error) -> Self {
        RociError::TemplateError(format!("Nickel error: {}", e))
    }
}
```

6. Add CLI fallback for when nickel-lang-core is problematic:
```rust
pub fn render_via_cli(
    template_path: &Path,
    variables: &HashMap<String, String>,
) -> Result<String, RociError> {
    // Write variables to temp file
    // Run: nickel export --format yaml < template.ncl
    // Parse output
}
```

**Verification:**
- Simple Nickel templates render correctly
- Variables are substituted
- Secrets are injected (marked appropriately)
- Invalid templates produce clear errors
- Output is valid docker-compose YAML
````

---

### Step 5.3: Infisical Integration

````text
Building on the server, implement integration with Infisical for secrets and configuration storage.

**Context:** Infisical stores secrets, variables, and application definitions. ROCI authenticates users via Infisical.

**Requirements:**

1. Create `src/infisical/mod.rs`:
```
src/infisical/
├── mod.rs
├── client.rs
├── secrets.rs
└── auth.rs
```

2. In `src/infisical/client.rs`:
```rust
use reqwest::Client;

pub struct InfisicalClient {
    base_url: String,
    client_id: String,
    client_secret: String,
    http: Client,
    token: Option<String>,
}

impl InfisicalClient {
    pub async fn new(base_url: &str, client_id: &str, client_secret: &str) -> Result<Self, RociError>;

    /// Authenticate with Infisical and get access token
    async fn authenticate(&mut self) -> Result<(), RociError>;

    /// Ensure we have a valid token (refresh if needed)
    async fn ensure_authenticated(&mut self) -> Result<(), RociError>;
}
```

3. In `src/infisical/secrets.rs`:
```rust
impl InfisicalClient {
    /// Get all secrets for a project/environment
    pub async fn get_secrets(&mut self, project_id: &str, env: &str) -> Result<Vec<Secret>, RociError>;

    /// Get a single secret
    pub async fn get_secret(&mut self, project_id: &str, env: &str, key: &str) -> Result<Secret, RociError>;

    /// Create or update a secret
    pub async fn set_secret(&mut self, project_id: &str, env: &str, key: &str, value: &str) -> Result<(), RociError>;

    /// Delete a secret
    pub async fn delete_secret(&mut self, project_id: &str, env: &str, key: &str) -> Result<(), RociError>;
}

pub struct Secret {
    pub key: String,
    pub value: String,
    pub version: i32,
}
```

4. In `src/infisical/auth.rs`, implement user authentication:
```rust
impl InfisicalClient {
    /// Validate a user's session token
    pub async fn validate_user_token(&mut self, token: &str) -> Result<UserInfo, RociError>;

    /// Check if user has access to a project
    pub async fn check_project_access(&mut self, user_id: &str, project_id: &str) -> Result<bool, RociError>;
}

pub struct UserInfo {
    pub id: String,
    pub email: String,
    pub name: String,
}
```

5. Store application definitions in Infisical:
```rust
impl InfisicalClient {
    /// Get an application definition
    pub async fn get_application(&mut self, uri: &str) -> Result<ApplicationDefinition, RociError> {
        let key = format!("app:{}", uri.replace("/", "_"));
        let secret = self.get_secret(ROCI_PROJECT, "production", &key).await?;
        serde_json::from_str(&secret.value).map_err(|e| RociError::Parse(e.to_string()))
    }

    /// Save an application definition
    pub async fn save_application(&mut self, app: &ApplicationDefinition) -> Result<(), RociError>;
}
```

6. Add appropriate error handling for Infisical API errors.

**Verification:**
- Client authenticates with Infisical
- Secrets can be read and written
- Application definitions are stored/retrieved
- Token refresh works correctly
````

---

### Step 5.4: Deployment Orchestration

````text
Building on all previous components, implement the complete deployment orchestration flow.

**Context:** "Save and Deploy" is an atomic operation that fetches templates, renders compose, validates, and deploys.

**Requirements:**

1. Create `src/server/deploy/mod.rs`:
```
src/server/deploy/
├── mod.rs
├── orchestrator.rs
├── validator.rs
└── steps.rs
```

2. In `src/server/deploy/orchestrator.rs`:
```rust
pub struct DeploymentOrchestrator {
    templates: TemplateCache,
    infisical: InfisicalClient,
    nickel: NickelRenderer,
    agents: Arc<RwLock<HashMap<AgentId, ConnectedAgent>>>,
}

impl DeploymentOrchestrator {
    /// Execute a full deployment
    pub async fn deploy(&mut self, request: DeployRequest) -> Result<DeployResult, RociError> {
        // Step 1: Fetch image templates
        let templates = self.fetch_templates(&request.images).await?;

        // Step 2: Fetch secrets and variables from Infisical
        let (secrets, variables) = self.fetch_config(&request.uri).await?;

        // Step 3: Render compose.yml via Nickel
        let compose_yml = self.render_compose(&templates, &variables, &secrets).await?;

        // Step 4: Validate compose.yml
        self.validate_compose(&compose_yml)?;

        // Step 5: Check agent is reachable
        let agent = self.get_connected_agent(&request.agent_id).await?;

        // Step 6-7: Send deployment command
        let result = agent.sender.send(ServerMessage::Deploy {
            app_id: request.uri.clone(),
            compose_yml,
            secrets: secrets.into_iter().map(|(k, v)| SecretRef { name: k, value: v }).collect(),
        }).await?;

        // Step 8: Save application definition to Infisical
        self.infisical.save_application(&request.to_definition()).await?;

        Ok(DeployResult { success: true })
    }
}
```

3. Implement each step as a separate function for clarity:
```rust
async fn fetch_templates(&mut self, images: &[ImageRef]) -> Result<Vec<String>, RociError> {
    let mut templates = Vec::new();
    for image in images {
        let template = self.templates.get_template(&image.name, &image.version).await?;
        templates.push(template);
    }
    Ok(templates)
}

async fn render_compose(
    &mut self,
    templates: &[String],
    variables: &HashMap<String, String>,
    secrets: &HashMap<String, String>,
) -> Result<String, RociError> {
    // Combine multiple templates into one compose file
    // Render with variables and secrets
}
```

4. In `src/server/deploy/validator.rs`:
```rust
pub fn validate_compose(compose_yml: &str) -> Result<(), RociError> {
    // Parse as YAML
    let value: serde_yaml::Value = serde_yaml::from_str(compose_yml)?;

    // Validate required fields
    // Check service definitions
    // Validate volume paths (no sensitive paths)
    // Check for common issues
}
```

5. Add deployment status tracking:
```rust
pub enum DeploymentStatus {
    Pending,
    FetchingTemplates,
    FetchingSecrets,
    Rendering,
    Validating,
    Deploying,
    Completed,
    Failed { step: String, error: String },
}
```

6. Implement rollback on failure:
```rust
async fn deploy_with_rollback(&mut self, request: DeployRequest) -> Result<DeployResult, RociError> {
    match self.deploy(request.clone()).await {
        Ok(result) => Ok(result),
        Err(e) => {
            // Attempt rollback if we got far enough
            self.rollback(&request).await.ok();
            Err(e)
        }
    }
}
```

**Verification:**
- All 8 steps execute in order
- Failure at any step stops the process
- Clear error messages indicate which step failed
- Rollback cleans up partial deployments
- Successful deployment updates Infisical
````

---

### Step 5.5: Application Lifecycle UI

````text
Building on deployment, implement the web UI for full application lifecycle management.

**Context:** Users need to create, deploy, monitor, and manage applications through the UI.

**Requirements:**

1. Create/update templates:
```
templates/server/applications/
├── list.html
├── new.html
├── detail.html
├── edit.html
└── components/
    ├── service_card.html
    ├── deploy_status.html
    └── action_buttons.html
```

2. In `templates/server/applications/new.html`:
```html
{% extends "server/base.html" %}
{% block content %}
<h1>New Application</h1>
<form hx-post="/applications" hx-target="#result">
    <div class="form-group">
        <label>Application URI</label>
        <input type="text" name="uri" placeholder="https://blog.example.com" required>
    </div>

    <div class="form-group">
        <label>Target Agent</label>
        <select name="agent_id">
            {% for agent in agents %}
            <option value="{{ agent.id }}">{{ agent.hostname }}</option>
            {% endfor %}
        </select>
    </div>

    <div id="image-templates">
        <h3>Image Templates</h3>
        <button type="button" hx-get="/applications/template-selector"
                hx-target="#template-list" hx-swap="beforeend">
            Add Template
        </button>
        <div id="template-list"></div>
    </div>

    <div id="variables">
        <h3>Variables</h3>
        <!-- Dynamic variable inputs based on selected templates -->
    </div>

    <div id="secrets">
        <h3>Secrets</h3>
        <!-- Secret input fields -->
    </div>

    <button type="submit" class="btn-primary">Save and Deploy</button>
</form>
<div id="result"></div>
{% endblock %}
```

3. In `templates/server/applications/detail.html`:
```html
{% extends "server/base.html" %}
{% block content %}
<div class="app-header">
    <h1>{{ application.name }}</h1>
    <span class="status-badge {{ application.status }}">{{ application.status }}</span>
</div>

<div class="actions">
    {% if application.state == "Managed" %}
    <button hx-post="/applications/{{ application.uri }}/stop"
            class="btn-warning">Stop</button>
    <button hx-post="/applications/{{ application.uri }}/start"
            class="btn-success">Start</button>
    <button hx-post="/applications/{{ application.uri }}/restart"
            class="btn-info">Restart</button>
    <button hx-get="/applications/{{ application.uri }}/delete-confirm"
            hx-target="#modal" class="btn-danger">Delete</button>
    {% endif %}
</div>

<div class="services">
    <h2>Services</h2>
    {% for container in containers %}
    <div class="service-card">
        <span class="name">{{ container.name }}</span>
        {% include "components/container_status.html" %}
        <button hx-get="/containers/{{ container.id }}/logs"
                hx-target="#logs-panel">View Logs</button>
    </div>
    {% endfor %}
</div>

<div id="logs-panel" class="logs-panel hidden">
    <!-- Log streaming area -->
</div>
{% endblock %}
```

4. Implement deletion confirmation:
```html
<!-- delete_confirm.html -->
<div class="modal">
    <h2>Delete Application</h2>
    <p>This will stop all containers. Data volumes will be preserved.</p>
    <form hx-delete="/applications/{{ application.uri }}">
        <label>Type the application name to confirm:</label>
        <input type="text" name="confirm_name" required>
        <button type="submit" class="btn-danger">Delete</button>
        <button type="button" onclick="closeModal()">Cancel</button>
    </form>
</div>
```

5. Add real-time deployment status with HTMX polling:
```html
<div hx-get="/applications/{{ app.uri }}/status"
     hx-trigger="every 2s"
     hx-swap="innerHTML">
    <span class="status">{{ status }}</span>
    {% if status == "Deploying" %}
    <div class="progress-bar">...</div>
    {% endif %}
</div>
```

6. Implement handlers in `src/server/web/applications.rs`:
```rust
pub async fn new_form(state: web::Data<AppState>) -> HttpResponse {
    let agents = state.agent_repo.list_approved().await.unwrap();
    let templates = state.template_cache.list_templates().await.unwrap();
    // Render new.html with agents and templates
}

pub async fn create(
    form: web::Form<CreateApplicationForm>,
    state: web::Data<AppState>,
) -> HttpResponse {
    let orchestrator = state.orchestrator.clone();

    match orchestrator.deploy(form.into_inner().into()).await {
        Ok(_) => HttpResponse::SeeOther()
            .append_header(("Location", format!("/applications/{}", form.uri)))
            .finish(),
        Err(e) => HttpResponse::BadRequest().body(format!("Deployment failed: {}", e)),
    }
}
```

**Verification:**
- New application form renders with agent and template options
- Variables are dynamically shown based on selected templates
- Deployment status updates in real-time
- Stop/Start/Restart actions work
- Delete requires confirmation and works correctly
````

---

## Phase 6: Integration and Polish

### Step 6.1: End-to-End Flow Testing

````text
Building on all previous components, implement integration tests for the complete flow.

**Context:** Ensure bootstrap → server → agent → deployment works end-to-end.

**Requirements:**

1. Create `tests/` directory with integration tests:
```
tests/
├── common/mod.rs
├── bootstrap_test.rs
├── server_test.rs
├── agent_test.rs
└── deployment_test.rs
```

2. In `tests/common/mod.rs`, create test helpers:
```rust
use testcontainers::{clients::Cli, images::postgres::Postgres, Container};

pub struct TestEnvironment {
    pub docker: Cli,
    pub postgres: Container<Postgres>,
    pub db_url: String,
}

impl TestEnvironment {
    pub async fn new() -> Self {
        let docker = Cli::default();
        let postgres = docker.run(Postgres::default());
        let db_url = format!(
            "postgres://postgres:postgres@localhost:{}/postgres",
            postgres.get_host_port_ipv4(5432)
        );
        Self { docker, postgres, db_url }
    }
}

pub async fn start_test_server(env: &TestEnvironment) -> String {
    // Start server on random port, return URL
}

pub async fn start_test_agent(server_url: &str, volume_base: &Path) -> AgentHandle {
    // Start agent connected to server
}
```

3. Add to Cargo.toml:
```toml
[dev-dependencies]
testcontainers = "0.21"
reqwest = { version = "0.12", features = ["json"] }
tokio-test = "0.4"
```

4. In `tests/server_test.rs`:
```rust
#[tokio::test]
async fn test_health_endpoint() {
    let env = TestEnvironment::new().await;
    let server_url = start_test_server(&env).await;

    let resp = reqwest::get(format!("{}/api/v1/health", server_url))
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);
    let body: serde_json::Value = resp.json().await.unwrap();
    assert_eq!(body["status"], "ok");
}

#[tokio::test]
async fn test_agent_registration() {
    let env = TestEnvironment::new().await;
    let server_url = start_test_server(&env).await;

    // Create CIDR policy for test
    // Start agent
    // Verify agent appears in /api/v1/agents with approved status
}
```

5. In `tests/deployment_test.rs`:
```rust
#[tokio::test]
async fn test_full_deployment() {
    let env = TestEnvironment::new().await;
    let server_url = start_test_server(&env).await;
    let agent = start_test_agent(&server_url, Path::new("/tmp/roci-test")).await;

    // Create application via API
    let app = CreateApplicationRequest {
        uri: "https://test.example.com".to_string(),
        images: vec![ImageRef { name: "nginx".to_string(), version: "1".to_string() }],
        agent_id: agent.id.clone(),
        variables: HashMap::new(),
    };

    let resp = reqwest::Client::new()
        .post(format!("{}/api/v1/applications", server_url))
        .json(&app)
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 201);

    // Verify container is running on agent
    // Verify application appears in list
}
```

6. Test error scenarios:
```rust
#[tokio::test]
async fn test_deployment_invalid_volume() {
    // Try to deploy with volume path outside allowed base
    // Verify deployment fails with appropriate error
}

#[tokio::test]
async fn test_agent_rejection() {
    // Configure reject policy
    // Try to register agent
    // Verify rejection
}
```

**Verification:**
- All integration tests pass
- Tests cover happy path and error cases
- Tests clean up resources after completion
````

---

### Step 6.2: Dockerfile and Container Build

````text
Building on the complete application, create the Dockerfile for the single-binary container image.

**Context:** ROCI is distributed as a single OCI container image with three operational modes.

**Requirements:**

1. Create `Dockerfile`:
```dockerfile
# Build stage
FROM rust:1.83-bookworm AS builder

WORKDIR /app

# Copy manifests
COPY Cargo.toml Cargo.lock ./

# Create dummy src to cache dependencies
RUN mkdir src && echo "fn main() {}" > src/main.rs
RUN cargo build --release && rm -rf src

# Copy real source
COPY src ./src
COPY templates ./templates
COPY migrations ./migrations

# Build the application
RUN touch src/main.rs && cargo build --release

# Runtime stage
FROM debian:bookworm-slim

# Install runtime dependencies
RUN apt-get update && apt-get install -y \
    ca-certificates \
    docker.io \
    docker-compose-plugin \
    && rm -rf /var/lib/apt/lists/*

# Copy binary from builder
COPY --from=builder /app/target/release/roci /usr/local/bin/roci

# Copy templates (if needed at runtime)
COPY --from=builder /app/templates /app/templates

# Set environment
ENV RUST_LOG=info

# Default entrypoint
ENTRYPOINT ["/usr/local/bin/roci"]

# Default command (can be overridden)
CMD ["--help"]
```

2. Create `.dockerignore`:
```
target/
.git/
.github/
*.md
!README.md
Dockerfile
.dockerignore
```

3. Create `docker-compose.dev.yml` for local development:
```yaml
version: "3.8"
services:
  postgres:
    image: postgres:17
    environment:
      POSTGRES_DB: roci_dev
      POSTGRES_USER: roci
      POSTGRES_PASSWORD: devpassword
    ports:
      - "5432:5432"
    volumes:
      - postgres_dev:/var/lib/postgresql/data

  roci:
    build: .
    command: ["server", "--port", "8080"]
    environment:
      DATABASE_URL: postgres://roci:devpassword@postgres/roci_dev
      RUST_LOG: debug
    ports:
      - "8080:8080"
    volumes:
      - /var/run/docker.sock:/var/run/docker.sock
    depends_on:
      - postgres

volumes:
  postgres_dev:
```

4. Create build script `scripts/build.sh`:
```bash
#!/bin/bash
set -e

VERSION=${1:-latest}

echo "Building ROCI version: $VERSION"

# Build the image
docker build -t ghcr.io/a8n-tools/roci:$VERSION .

# Tag as latest if not already
if [ "$VERSION" != "latest" ]; then
    docker tag ghcr.io/a8n-tools/roci:$VERSION ghcr.io/a8n-tools/roci:latest
fi

echo "Build complete!"
```

5. Create `.github/workflows/build.yml` for CI:
```yaml
name: Build and Push

on:
  push:
    branches: [main]
    tags: ['v*']

jobs:
  build:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4

      - name: Set up Docker Buildx
        uses: docker/setup-buildx-action@v3

      - name: Login to GHCR
        uses: docker/login-action@v3
        with:
          registry: ghcr.io
          username: ${{ github.actor }}
          password: ${{ secrets.GITHUB_TOKEN }}

      - name: Build and push
        uses: docker/build-push-action@v5
        with:
          context: .
          push: true
          tags: |
            ghcr.io/a8n-tools/roci:latest
            ghcr.io/a8n-tools/roci:${{ github.sha }}
          cache-from: type=gha
          cache-to: type=gha,mode=max
```

**Verification:**
- `docker build .` succeeds
- Container runs in each mode:
  - `docker run roci bootstrap --port 8888`
  - `docker run roci server`
  - `docker run roci agent --server ... --volume-base ...`
- Image size is reasonable (< 500MB ideally)
````

---

### Step 6.3: Documentation and README

````text
Building on the complete application, create user documentation.

**Context:** Users need clear instructions for deploying and using ROCI.

**Requirements:**

1. Create `README.md`:
```markdown
# ROCI — Rust OCI

Container management for homelabs and small teams.

## Quick Start

### Bootstrap

Run the bootstrap wizard to deploy the ROCI stack:

\`\`\`bash
docker run -it --rm \
  -v /var/run/docker.sock:/var/run/docker.sock \
  -p 8888:8888 \
  ghcr.io/a8n-tools/roci:latest bootstrap --port 8888
\`\`\`

Open http://localhost:8888 and follow the wizard.

### Add an Agent

On each Docker host you want to manage:

\`\`\`bash
docker run -d \
  -v /var/run/docker.sock:/var/run/docker.sock \
  ghcr.io/a8n-tools/roci:latest agent \
  --server https://your-roci-server.com \
  --volume-base /opt/roci/data
\`\`\`

## Features

- **Single Binary**: Bootstrap, server, and agent in one container
- **Infisical Integration**: Secrets management built-in
- **Policy-Based Approval**: Flexible agent registration
- **Nickel Templates**: Type-safe configuration

## Documentation

- [Architecture Overview](docs/architecture.md)
- [Configuration Guide](docs/configuration.md)
- [API Reference](docs/api.md)
- [Template Authoring](docs/templates.md)

## License

MIT
```

2. Create `docs/architecture.md` with system architecture documentation.

3. Create `docs/configuration.md` with configuration options.

4. Create `docs/api.md` with API endpoint documentation.

5. Add inline documentation to key modules:
```rust
//! # ROCI Server
//!
//! The server mode provides the central management interface for ROCI.
//!
//! ## Architecture
//!
//! The server consists of:
//! - Web UI (Askama + HTMX)
//! - REST API (`/api/v1/*`)
//! - WebSocket endpoint for agents (`/ws/agent`)
//!
//! ## Example
//!
//! ```bash
//! roci server --port 8080
//! ```
```

**Verification:**
- README renders correctly on GitHub
- All documentation links work
- `cargo doc` generates docs without warnings
````

---

### Step 6.4: Final Integration and Cleanup

````text
Perform final integration, cleanup, and prepare for release.

**Context:** Ensure all components work together and the codebase is clean.

**Requirements:**

1. Run all lints and fix issues:
```bash
cargo clippy -- -D warnings
cargo fmt --check
```

2. Ensure all tests pass:
```bash
cargo test
cargo test --test '*' # integration tests
```

3. Verify the complete flow works:
   - Bootstrap deploys stack
   - Server starts and serves UI
   - Agent registers and is approved
   - Application deploys successfully
   - Lifecycle actions work (stop, start, restart, delete)

4. Review and clean up:
   - Remove any TODO comments that should be addressed
   - Ensure error messages are user-friendly
   - Verify logging is appropriate (not too verbose, not too quiet)

5. Create `CHANGELOG.md`:
```markdown
# Changelog

## [0.1.0] - 2024-XX-XX

### Added
- Initial release
- Bootstrap wizard for stack deployment
- Server mode with web UI and API
- Agent mode for Docker host management
- Policy-based agent approval
- Nickel template rendering
- Infisical integration for secrets
- mTLS for agent communication
```

6. Tag the release:
```bash
git tag -a v0.1.0 -m "Initial release"
```

**Verification:**
- All CI checks pass
- Container builds and runs
- Documentation is complete
- No critical TODOs remain
- Changelog is up to date
````

---

## Summary

This implementation plan breaks ROCI into **6 phases** with **23 steps** total:

| Phase           | Steps  | Focus                                    |
|-----------------|--------|------------------------------------------|
| 1. Foundation   | 5      | Project setup, types, Docker integration |
| 2. Bootstrap    | 3      | Web wizard, stack deployment             |
| 3. Server       | 6      | API, WebSocket, policies, UI             |
| 4. Agent        | 4      | Discovery, connection, commands, mTLS    |
| 5. Applications | 5      | Templates, Nickel, Infisical, deployment |
| 6. Integration  | 4      | Testing, Docker build, docs, cleanup     |

Each step builds on previous steps with no orphaned code. The prompts are designed for incremental progress with verification at each stage.
