# Architecture Overview

ROCI is designed as a distributed container management system with three operational modes that work together to provide a complete solution.

## System Overview

```
                                    ┌─────────────────┐
                                    │   Infisical     │
                                    │ (Secrets Mgmt)  │
                                    └────────┬────────┘
                                             │
┌─────────────────────────────────────────────────────────────────────────┐
│                            ROCI Server                                   │
│                                                                          │
│  ┌────────────────┐  ┌────────────────┐  ┌────────────────────────────┐ │
│  │    Web UI      │  │   REST API     │  │    WebSocket Handler       │ │
│  │   (Port 80)    │  │  (/api/v1/*)   │  │      (/ws/agent)           │ │
│  │                │  │                │  │                            │ │
│  │  - Dashboard   │  │  - Agents      │  │  - Agent Registration     │ │
│  │  - Agents      │  │  - Apps        │  │  - Heartbeats             │ │
│  │  - Apps        │  │  - Policies    │  │  - Commands               │ │
│  │  - Settings    │  │  - Health      │  │  - Results                │ │
│  └────────────────┘  └────────────────┘  └────────────────────────────┘ │
│                              │                         │                 │
│  ┌───────────────────────────┴─────────────────────────┴───────────────┐│
│  │                         Application State                            ││
│  │                                                                      ││
│  │  ┌─────────────┐  ┌─────────────┐  ┌─────────────┐  ┌─────────────┐ ││
│  │  │  Policies   │  │   Agents    │  │    Apps     │  │  Sessions   │ ││
│  │  │  Evaluator  │  │  Registry   │  │   Store     │  │   Manager   │ ││
│  │  └─────────────┘  └─────────────┘  └─────────────┘  └─────────────┘ ││
│  └──────────────────────────────────────────────────────────────────────┘│
│                                    │                                     │
│  ┌─────────────────────────────────┴───────────────────────────────────┐│
│  │                          PostgreSQL                                  ││
│  │                                                                      ││
│  │   agents | applications | approval_policies | sessions | audit_log  ││
│  └──────────────────────────────────────────────────────────────────────┘│
└─────────────────────────────────────────────────────────────────────────┘
                                    │
          ┌─────────────────────────┼─────────────────────────┐
          │                         │                         │
          ▼                         ▼                         ▼
   ┌─────────────┐           ┌─────────────┐           ┌─────────────┐
   │   Agent 1   │           │   Agent 2   │           │   Agent N   │
   │             │           │             │           │             │
   │ ┌─────────┐ │           │ ┌─────────┐ │           │ ┌─────────┐ │
   │ │Discovery│ │           │ │Discovery│ │           │ │Discovery│ │
   │ └─────────┘ │           │ └─────────┘ │           │ └─────────┘ │
   │ ┌─────────┐ │           │ ┌─────────┐ │           │ ┌─────────┐ │
   │ │Executor │ │           │ │Executor │ │           │ │Executor │ │
   │ └─────────┘ │           │ └─────────┘ │           │ └─────────┘ │
   │ ┌─────────┐ │           │ ┌─────────┐ │           │ ┌─────────┐ │
   │ │ Docker  │ │           │ │ Docker  │ │           │ │ Docker  │ │
   │ │ Daemon  │ │           │ │ Daemon  │ │           │ │ Daemon  │ │
   │ └─────────┘ │           │ └─────────┘ │           │ └─────────┘ │
   └─────────────┘           └─────────────┘           └─────────────┘
```

## Components

### Bootstrap Mode

The bootstrap wizard is a web-based setup tool that helps deploy the complete ROCI stack:

1. **Domain Configuration** - Set the domain name for your ROCI installation
2. **Admin Credentials** - Configure the administrator account
3. **TOTP Setup** - Generate TOTP secret for agent authentication
4. **Stack Deployment** - Deploy PostgreSQL, Infisical, and ROCI server

The bootstrap mode generates a Docker Compose file and deploys all services automatically.

### Server Mode

The server is the central management component:

#### Web UI (`/`)
- Built with Askama templates and HTMX for dynamic updates
- Dashboard showing system status and recent activity
- Agent management with approval workflows
- Application deployment and monitoring
- Policy configuration

#### REST API (`/api/v1/`)
- JSON-based RESTful API
- Full CRUD operations for all resources
- Health check endpoints
- Authentication via session tokens

#### WebSocket Handler (`/ws/agent`)
- Real-time bidirectional communication with agents
- Agent registration and approval flow
- Command dispatch and result collection
- Heartbeat monitoring

### Agent Mode

Agents run on Docker hosts and execute commands from the server:

#### Container Discovery
- Scans Docker daemon for running containers
- Identifies managed vs unmanaged containers
- Reports container state in heartbeats

#### Command Executor
- Receives commands via WebSocket
- Executes Docker Compose operations
- Validates volume paths for security
- Reports results back to server

#### Connection Manager
- Maintains WebSocket connection to server
- Handles automatic reconnection
- Sends periodic heartbeats

## Data Flow

### Agent Registration

```
Agent                          Server
  │                              │
  ├─── Registration Request ────►│
  │    (hostname, IP, volume)    │
  │                              │
  │                              ├── Evaluate Policies
  │                              │
  │◄── Registration Response ────┤
  │    (approved/pending/reject) │
  │                              │
```

### Deployment Flow

```
User        Server                Agent
  │           │                     │
  ├── Create ─►│                     │
  │   App      │                     │
  │           ├── Store in DB       │
  │           │                     │
  ├── Deploy ─►│                     │
  │            │                     │
  │            ├─── Deploy Cmd ─────►│
  │            │                     ├── Pull Images
  │            │                     ├── Create Containers
  │            │                     ├── Start Services
  │            │◄── Result ──────────┤
  │            │                     │
  │◄── Status ─┤                     │
  │            │                     │
```

## Security

### Agent Authentication

Agents can be authenticated using multiple methods:

1. **CIDR Policies** - Auto-approve agents from trusted networks
2. **Reverse DNS** - Match agents by DNS pattern
3. **TOTP Codes** - Time-based one-time passwords
4. **Time Windows** - Limit registration to specific periods
5. **Manual Approval** - Human verification required

### Volume Path Validation

Agents validate all volume mounts against their configured base path:
- Prevents container escape via path traversal
- Blocks symlink attacks
- Ensures containers can only access approved directories

### TLS/mTLS Support

- All WebSocket connections can use TLS
- Certificate fingerprint verification for agents
- Support for mutual TLS authentication

## Database Schema

### Tables

| Table | Description |
|-------|-------------|
| `agents` | Registered agents with status and metadata |
| `applications` | Application definitions with compose YAML |
| `approval_policies` | Agent approval/rejection rules |
| `sessions` | Web UI authentication sessions |
| `deployments` | Deployment history and status |
| `audit_log` | Security and compliance audit trail |

## Technology Stack

- **Runtime**: Rust with Tokio async runtime
- **Web Framework**: Actix-web
- **Templates**: Askama (compile-time templates)
- **Database**: PostgreSQL with sqlx
- **Container Management**: Bollard (Docker API client)
- **Configuration**: Nickel (type-safe templates)
- **Secrets**: Infisical integration
