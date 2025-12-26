# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working on this repository.

## Project Overview

ROCI (Rust OCI Container Management) is a container management system for OCI-compliant containers (Docker). It provides a unified interface for deploying, managing, and monitoring containerized applications across one or more hosts.

## Build Commands

```bash
# Build the project
cargo build

# Build for release
cargo build --release

# Run tests (unit tests only, no Docker required)
cargo test --lib

# Run all tests including integration tests (requires Docker)
cargo test

# Run a specific test
cargo test test_name

# Lint with clippy (strict - all warnings are errors)
cargo clippy -- -D warnings

# Format code
cargo fmt

# Check formatting without modifying
cargo fmt --check

# Generate documentation
cargo doc --no-deps --open

# Run the application
cargo run -- bootstrap --port 8080
cargo run -- server --port 3000 --database-url postgres://user:pass@host/db
cargo run -- agent --server ws://server:3000/ws/agent --volume-base /opt/roci/data
```

## Architecture

ROCI operates in three distinct modes:

### 1. Bootstrap Mode (`src/bootstrap/`)
Web-based setup wizard for initial deployment. Guides users through:
- Domain configuration
- Admin credential setup
- TOTP authentication configuration
- Automatic deployment of PostgreSQL, Infisical, and ROCI server

### 2. Server Mode (`src/server/`)
Central management component with:
- **Web UI** (`src/server/web/`): Dashboard, agents, applications, settings views
- **REST API** (`src/server/api/`): Endpoints at `/api/v1/*` for programmatic access
- **WebSocket Handler** (`src/server/websocket.rs`): Real-time agent communication at `/ws/agent`
- **Middleware** (`src/server/middleware/`): Authentication and session management
- **Policies** (`src/server/policies/`): Agent approval policy matching
- **Deploy** (`src/server/deploy/`): Application deployment orchestration

### 3. Agent Mode (`src/agent/`)
Runs on Docker hosts to:
- Connect to server via WebSocket with automatic reconnection
- Report container state via heartbeats
- Execute Docker Compose operations (deploy, start, stop, remove)
- Validate volume paths for security

## Key Modules

| Module | Purpose |
|--------|---------|
| `src/types/` | Core domain types (Agent, Application, Container, Policy) |
| `src/db/` | PostgreSQL repositories using SQLx |
| `src/docker/` | Docker API integration via Bollard |
| `src/templates/` | Template parsing, Nickel rendering, Git-based repository |
| `src/infisical/` | Secrets management integration |
| `src/security/` | Volume validation and mTLS certificate handling |
| `src/error.rs` | Unified error types with `thiserror` |

## Technology Stack

- **Runtime**: Tokio async runtime
- **Web Framework**: Actix-web with Askama templates
- **Database**: PostgreSQL 13+ with SQLx (compile-time checked queries)
- **WebSocket**: tokio-tungstenite (agent), actix-ws (server)
- **Docker**: Bollard for Docker API
- **Templates**: Nickel language for type-safe configuration
- **TLS**: rcgen/rustls for mTLS support

## Database

Database migrations are in `migrations/`. SQLx is configured for compile-time query checking.

```bash
# Run migrations (server does this automatically on startup)
sqlx migrate run

# Create a new migration
sqlx migrate add migration_name
```

## Testing

- **Unit tests**: Inline in source files, run with `cargo test --lib`
- **Integration tests**: In `tests/` directory, require Docker and PostgreSQL
- **Test utilities**: `tests/common/mod.rs` provides `TestEnvironment`, `TestClient`, and test server helpers

Integration tests use testcontainers for PostgreSQL, so no manual database setup is needed.

## Code Style

- Run `cargo fmt` before committing
- All clippy warnings must pass: `cargo clippy -- -D warnings`
- Use `tracing` for logging, not `println!`
- Error handling uses the custom `RociError` type from `src/error.rs`
- Prefer `.parse()` method naming over `from_str()` to avoid confusion with `std::str::FromStr`

## Configuration

Environment variables:
- `RUST_LOG`: Logging level (default: "info")
- `DATABASE_URL`: PostgreSQL connection string (server mode)

See `docs/configuration.md` for complete configuration reference.

## API Documentation

REST API endpoints are documented in `docs/api.md`. Key endpoints:
- `GET /api/v1/agents` - List agents
- `POST /api/v1/applications` - Create application
- `POST /api/v1/applications/{id}/deploy` - Deploy application

## WebSocket Protocol

Agent-server communication uses JSON messages. See `src/types/messages.rs` for:
- `AgentMessage`: Messages from agent to server
- `ServerMessage`: Messages from server to agent

## Important Patterns

1. **Repository Pattern**: Database access through repository structs in `src/db/`
2. **Actor-like State**: Server uses `Arc<Mutex<...>>` for shared state
3. **Policy Matching**: Agent approval uses priority-ordered policy evaluation
4. **Template Variables**: Support `${VAR}` and `${VAR:-default}` syntax
