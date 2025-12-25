# ocim — Open Container Initiative Manager

## Product Requirements Document — Phase 1 (MVP)

*Working name. Will be rebranded before release.*

---

## Executive Summary

ocim is a container management system for OCI-compliant containers (Docker). It provides a unified interface for deploying, managing, and monitoring containerized applications across one or more hosts. The key differentiator is a built-in configuration management database (CMDB) powered by Infisical for secrets and parameters, with templating support via Nickel.

Phase 1 targets home labs and small teams with a single administrator. The system is designed for small to medium scale deployments (fewer than 50,000 agents) with security as the primary concern and user experience as the secondary concern.

---

## Architecture Overview

### Single Binary, Three Modes

The system is distributed as a single OCI container image with three operational modes:

| Mode          | Description                                                                                                         |
|---------------|---------------------------------------------------------------------------------------------------------------------|
| **bootstrap** | Web-based setup wizard that deploys the complete server stack including Infisical, PostgreSQL, and the ocim server. |
| **server**    | Central management server providing web UI, API, and agent coordination.                                            |
| **agent**     | Runs on each Docker host, receives commands from server, manages local containers.                                  |

### Deployed Stack

Bootstrap deploys the following services as a single managed application:

| Service       | Purpose                                                        |
|---------------|----------------------------------------------------------------|
| PostgreSQL 17 | Shared database for Infisical and ocim (agent state, sessions) |
| Infisical     | Secrets management, configuration storage, user authentication |
| ocim server   | Application logic, web UI, API, WebSocket endpoint             |

### Technology Stack

| Component              | Technology                                     |
|------------------------|------------------------------------------------|
| Language               | Rust                                           |
| Web Framework          | Actix Web (API + Web UI in same binary)        |
| Templating (Web)       | Askama + HTMX                                  |
| Configuration Language | Nickel (nickel-lang-core crate, CLI fallback)  |
| Messaging              | WebSockets (embedded in Actix Web)             |
| Docker Integration     | bollard crate (Docker API), docker compose CLI |
| Database               | PostgreSQL                                     |
| Secrets/Config         | Infisical                                      |

---

## Bootstrap Process

### Invocation

```bash
docker run -it --rm \
  -v /var/run/docker.sock:/var/run/docker.sock \
  -p 8888:8888 \
  ghcr.io/a8n-tools/ocim:latest bootstrap --port 8888
```

**Security Note:** Docker socket access is required to manage OCI containers.

### Web-Based Setup Wizard

User opens browser and navigates to the bootstrap URL. The wizard collects:

1. Domain or IP address for the server
2. Admin username
3. Admin password
4. TOTP setup (QR code scan + confirmation code)

### Deployment Actions

Upon clicking Deploy, the bootstrap process:

1. Deploys hardcoded compose.yml containing PostgreSQL, Infisical, and ocim server
2. Creates first Infisical admin user with provided credentials
3. Stores Infisical credentials in Docker Secrets
4. Displays recovery credentials (must be saved by user)
5. Exits after confirmation

### Recovery Credentials

User must type "I HAVE SAVED THIS" before bootstrap completes. Displayed credentials include Infisical Client ID and Client Secret. These are required for break-glass recovery scenarios. Phase 1 does not include encrypted local cache; if Infisical is down, the system is down.

### Phase 1 Limitations

Phase 1 does not support running the ocim server behind a reverse proxy like Traefik. Users with networking expertise may manually configure this after bootstrap.

---

## Agent Registration & Security

### Invocation

```bash
docker run -d \
  -v /var/run/docker.sock:/var/run/docker.sock \
  ghcr.io/a8n-tools/ocim:latest agent \
  --server https://ocim.example.com \
  --volume-base /opt/ocim/data \
  --totp 847291
```

### Policy-Based Approval

Instead of join tokens, agent registration uses a rule engine. The server evaluates incoming agents against configurable policies with first-match-wins semantics.

| Method            | Use Case                                    | Friction   |
|-------------------|---------------------------------------------|------------|
| CIDR/Subnet       | Same LAN, home lab, trusted network         | Zero       |
| TOTP challenge    | Server shows code, user passes to agent CLI | Low        |
| DNS TXT record    | Prove domain ownership                      | Low-Medium |
| Reverse DNS (PTR) | Enterprise with managed DNS                 | Zero       |
| Time window       | "Allow new agents for 5 minutes" button     | Zero       |
| Manual approval   | Default fallback, review pending queue      | Medium     |

### Example Policy Configuration

```yaml
approval_policies:
  - name: "Home Lab"
    match:
      cidr: "192.168.1.0/24"
    action: approve

  - name: "Corporate Hosts"
    match:
      reverse_dns: "*.internal.corp.com"
      cidr: "10.0.0.0/8"
    action: approve

  - name: "TOTP Override"
    match:
      totp: valid
    action: approve

  - name: "Default"
    action: pending
```

### mTLS After Approval

Upon approval, the agent generates a keypair and CSR. The server signs the CSR and returns a certificate. All subsequent communication uses mutual TLS. The agent's private key never leaves the agent.

### Communication Protocol

Agents connect to the server via WebSocket at `wss://server:8080/ws/agent`. The connection is bidirectional and supports:

- Heartbeat with container state
- Deployment commands
- Deployment results
- Log streaming

State visibility uses polling with on-demand refresh. Agents send heartbeat plus basic state every N seconds. The server can request immediate state when a user is actively viewing an application.

### Message Types

```rust
enum AgentMessage {
    Heartbeat { containers: Vec<ContainerState> },
    DeployResult { app_id: String, success: bool, error: Option<String> },
    LogStream { container_id: String, line: String },
}

enum ServerMessage {
    Deploy { app_id: String, compose_yml: String, secrets: Vec<Secret> },
    Stop { app_id: String },
    Start { app_id: String },
    Delete { app_id: String },
    StreamLogs { container_id: String },
}
```

### Bootstrap Discovery

When an agent starts, it queries the Docker API for existing containers, networks, volumes, and images. This inventory is sent to the server and marked as "unmanaged." Containers are grouped by the `com.docker.compose.project` label when present; standalone containers are listed individually.

---

## Application Model

### Structure

Applications are identified by a URI (typically a URL). Each application is represented by one compose.yml file composed of one or more Docker services. Phase 1 supports single-instance deployments only; cluster deployments are Phase 2+.

### Management States

| State         | Description                                                                    |
|---------------|--------------------------------------------------------------------------------|
| **Unmanaged** | Discovered on agent boot. Read-only in UI. Can view, inspect, start, and stop. |
| **Managed**   | Deployed by ocim. Source of truth in Infisical. Full lifecycle control.        |

When converting unmanaged to managed, user is warned that future changes must be made through ocim. Multiple standalone containers can be grouped into a single application during import.

### Image Templates

Reusable image templates are stored in a Git repository fetched via HTTP. Templates are versioned by filename with the pattern `template-vN.yml` (e.g., `postgres/template-v18.yml`). Phase 1 always uses HEAD of the default branch; branch/tag/commit selection is Phase 2.

```
Image Template Catalog (Git Repo via HTTP)
├── mariadb/
│   ├── template-v10.yml
│   └── template-v11.yml
├── postgres/
│   ├── template-v14.yml
│   └── template-v18.yml
├── ghost/
│   └── template-v5.yml
└── traefik/
    └── template-v3.yml
```

Templates are authored by the system maintainer, not end users. The Nickel configuration language provides typing, contracts, and validation. Applications compose multiple image templates and inject variables/secrets.

### Example Image Template (Nickel)

```nickel
# postgres/template-v18.ncl
{
  image = "postgres:18",
  environment = {
    POSTGRES_DB = db_name,
    POSTGRES_USER = db_user,
    POSTGRES_PASSWORD = secrets.db_password,
  },
  healthcheck = {
    test = ["CMD", "pg_isready", "-U", db_user],
    interval = "10s",
  },
}
```

### Example Application Definition

```yaml
# Stored in Infisical
application:
  uri: "https://blog.example.com"
  images:
    - template: ghost-5
      name: ghost
    - template: mariadb-11
      name: db
```

### Storage Locations

| Data Type               | Location                   |
|-------------------------|----------------------------|
| Secrets                 | Infisical                  |
| Variables               | Infisical                  |
| Application definitions | Infisical                  |
| Image templates         | Git repository (HTTP)      |
| Agent state/sessions    | PostgreSQL (ocim database) |

---

## Deployment Flow

### Save and Deploy (Atomic Operation)

The "Save and Deploy" button triggers an atomic operation. All steps must succeed; failure at any step stops the process and shows an error to the user.

| Step  | Action                                                 |
|-------|--------------------------------------------------------|
| 1     | Fetch image templates from Git repository              |
| 2     | Fetch secrets and variables from Infisical             |
| 3     | Render compose.yml via Nickel                          |
| 4     | Validate compose.yml                                   |
| 5     | Check agent is reachable                               |
| 6     | Push secrets to Docker Secrets via bollard             |
| 7     | Pipe compose.yml to `docker compose --file - up -d`    |
| 8     | Save application definition to Infisical (now managed) |

**Key Design Decision:** The compose.yml is piped directly to docker compose and not stored on the agent filesystem. Docker manages the running state; ocim does not manage compose files on agents. This ensures the server is the single source of truth.

### Lifecycle Actions

| Action  | Docker Effect                             | Data on Disk  |
|---------|-------------------------------------------|---------------|
| Stop    | `docker compose stop`                     | Retained      |
| Start   | `docker compose start`                    | N/A           |
| Restart | `docker compose restart`                  | N/A           |
| Delete  | `docker compose down -v` + remove secrets | **RETAINED**  |

Delete requires confirmation by typing the application name. Phase 1 never deletes user data on disk, following the Syncthing approach.

### Health Indication

Container states are shown in the UI:

| Container State  | UI Indication                 |
|------------------|-------------------------------|
| Running          | Green                         |
| Restart loop     | Red + "Unhealthy: restarting" |
| Exited           | Yellow + exit code            |

No auto-remediation is performed; users investigate and fix issues manually.

---

## Volume Management

### Configuration

Each agent is configured with a single allowed base path during bootstrap (e.g., `--volume-base /opt/ocim/data`). Directories are auto-created under this path as needed. Phase 2 will support multiple base paths with server-side selection.

**CLI Help Note:** If your system has multiple drives, mount or bind mount them under a single directory and use that path.

### Security: Deny List

The following paths are rejected regardless of allowed base, per the Linux Filesystem Hierarchy Standard:

```
/bin
/boot
/dev
/etc
/lib
/lib32
/lib64
/libx32
/proc
/root
/run
/sbin
/sys
/usr
/var/run
/var/lock
```

### Validation Logic

Path validation checks:

1. Is path under allowed_base? → Yes, continue
2. Does path match deny list? → No, continue
3. Does path contain symlink escape? → Resolve real path, re-check
4. Create directory with 755 permissions

---

## User Authentication

User authentication is delegated to Infisical. Users log into Infisical, and ocim validates their project membership for authorization. This eliminates password and TOTP management from ocim's codebase.

Phase 1 supports admin accounts only. All admins have full access. Role-based access control (editor, viewer) is Phase 2+.

---

## Logging and Observability

| Component      | Approach                                           |
|----------------|----------------------------------------------------|
| Server logs    | stdout (Docker logging driver handles persistence) |
| Agent logs     | stdout (Docker logging driver handles persistence) |
| Container logs | On-demand streaming via UI (not stored by ocim)    |
| Audit trail    | Phase 2                                            |

---

## Web UI

### Architecture

The web UI is server-rendered using Askama templates with HTMX for interactivity. The API and web routes share the same Actix Web binary but are separated by scope:

| Scope       | Response Format  | Auth Method         |
|-------------|------------------|---------------------|
| `/api/v1/*` | JSON             | Bearer token / mTLS |
| `/*`        | HTML             | Session cookie      |

### Project Structure

```
src/
├── main.rs
├── server/
│   ├── mod.rs
│   ├── api/
│   │   ├── mod.rs
│   │   ├── agents.rs      # /api/v1/agents
│   │   ├── compose.rs     # /api/v1/compose
│   │   ├── secrets.rs     # /api/v1/secrets
│   │   └── health.rs      # /api/v1/health
│   └── web/
│       ├── mod.rs
│       ├── dashboard.rs   # /
│       ├── agents.rs      # /agents
│       └── compose.rs     # /compose
├── agent/
│   └── ...
└── bootstrap/
    └── ...
```

### Pages

- **Login:** Delegated to Infisical
- **Dashboard:** Overview of agents, applications, health status
- **Agents:** List agents, approve pending, view status
- **Applications:** List managed and unmanaged, filter by agent
- **Application Detail:** View/edit compose, services, start/stop/delete
- **Containers:** Standalone unmanaged containers, import flow
- **Logs:** On-demand container log streaming
- **Users:** List admin accounts (managed via Infisical)
- **Settings:** Agent approval policies, Git repo configuration

---

## Network Management

Phase 1 leaves Docker network management to the user in the compose file. Phase 2+ will introduce server-managed networks with a standard naming convention:

- `network-traefik-public` — Shared Traefik ingress
- `network-{app}-private` — Per-application isolated networks

---

## Phase 2+ Backlog

The following features are explicitly out of scope for Phase 1:

- Cluster deployments (deploy one application to multiple agents)
- Encrypted local cache for Infisical offline scenarios
- OIDC/OAuth2 authentication
- Role-based access control (editor, viewer roles)
- Full filesystem management
- Backup/restore functionality
- Audit trail
- Multiple volume base paths
- Server-managed network naming convention
- Git branch/tag/commit selection for image templates
- Dioxus IDE-like editor for compose files
- Deployment queue
- ocim server behind reverse proxy (Traefik)

---

## Project Information

| Attribute       | Value                                    |
|-----------------|------------------------------------------|
| Working Name    | ocim (Open Container Initiative Manager) |
| Repository      | github.com/a8n-tools/ocim                |
| Container Image | ghcr.io/a8n-tools/ocim:latest            |
| Binaries        | None — container-only distribution       |

**Note:** The project will be rebranded before release to avoid confusion with Oracle's OCI Manager (Oracle Cloud Infrastructure).

---

## Appendix: Key Dependencies

### Rust Crates

| Crate            | Purpose                      |
|------------------|------------------------------|
| actix-web        | Web framework                |
| actix-ws         | WebSocket support            |
| askama           | Template engine              |
| bollard          | Docker API client            |
| nickel-lang-core | Configuration language       |
| sqlx             | PostgreSQL driver            |
| reqwest          | HTTP client (Infisical, Git) |
| rustls           | TLS implementation           |
| rcgen            | Certificate generation       |

### External Services

| Service    | Purpose                    |
|------------|----------------------------|
| Infisical  | Secrets, config, user auth |
| PostgreSQL | Agent state, sessions      |
| Docker     | Container runtime          |

---

## Appendix: Example Workflows

### Home Lab Setup

1. User runs bootstrap on their NAS/server
2. Opens browser to setup wizard
3. Sets domain, creates admin account with TOTP
4. Saves recovery credentials
5. Logs into ocim via Infisical
6. Existing containers discovered as "unmanaged"
7. Creates approval policy: auto-approve 192.168.1.0/24
8. Runs agent on same machine or other hosts
9. Agents auto-approved, start reporting state
10. User imports existing containers or deploys new applications

### Deploying a New Application

1. User clicks "New Application"
2. Enters URI (e.g., https://blog.example.com)
3. Selects image templates (ghost-5, mariadb-11)
4. Configures variables (domain, database name)
5. Adds secrets (database password, API keys)
6. Selects target agent
7. Clicks "Save and Deploy"
8. System renders compose.yml, validates, deploys
9. Application appears in dashboard with health status

### Importing Existing Containers

1. User navigates to "Containers" page
2. Selects multiple standalone containers
3. Clicks "Group as Application"
4. Enters application URI
5. Uploads or creates compose.yml
6. Acknowledges warning about managed state
7. Containers stopped and recreated from compose
8. Application now managed by ocim
