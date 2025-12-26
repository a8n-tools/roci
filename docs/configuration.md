# Configuration Guide

ROCI can be configured through command-line arguments and environment variables. This guide covers all configuration options for each operational mode.

## Common Environment Variables

| Variable | Description | Default |
|----------|-------------|---------|
| `RUST_LOG` | Log level (trace, debug, info, warn, error) | `info` |
| `ROCI_TEMPLATES_DIR` | Path to templates directory | `/app/templates` |

## Bootstrap Mode

The bootstrap wizard helps you deploy the complete ROCI stack (PostgreSQL, Infisical, and ROCI server).

### Command

```bash
roci bootstrap [OPTIONS]
```

### Options

| Option | Environment | Default | Description |
|--------|-------------|---------|-------------|
| `-p, --port <PORT>` | — | `8888` | Port to run the bootstrap web wizard on |

### Example

```bash
# Run bootstrap wizard on default port
roci bootstrap

# Run on custom port
roci bootstrap --port 9999
```

### Docker

```bash
docker run -it --rm \
  -v /var/run/docker.sock:/var/run/docker.sock \
  -p 8888:8888 \
  ghcr.io/a8n-tools/roci:latest bootstrap --port 8888
```

## Server Mode

The server provides the web UI, REST API, and WebSocket handler for agent coordination.

### Command

```bash
roci server [OPTIONS]
```

### Options

| Option | Environment | Default | Description |
|--------|-------------|---------|-------------|
| `-p, --port <PORT>` | — | `8080` | Port to run the server on |
| `--database-url <URL>` | `DATABASE_URL` | `postgres://roci:roci@localhost:5432/roci` | PostgreSQL connection string |

### Example

```bash
# Run with default settings
roci server

# Run with custom port and database
roci server --port 3000 --database-url postgres://user:pass@db.example.com:5432/roci
```

### Docker

```bash
docker run -d \
  --name roci-server \
  -v /var/run/docker.sock:/var/run/docker.sock \
  -p 8080:8080 \
  -e DATABASE_URL=postgres://roci:password@your-db:5432/roci \
  ghcr.io/a8n-tools/roci:latest server --port 8080
```

## Agent Mode

Agents run on Docker hosts and execute commands from the server.

### Command

```bash
roci agent [OPTIONS]
```

### Options

| Option | Environment | Default | Description |
|--------|-------------|---------|-------------|
| `-s, --server <URL>` | — | *required* | WebSocket URL of the ROCI server (e.g., `ws://server:8080/ws/agent`) |
| `-v, --volume-base <PATH>` | — | *required* | Base path for volume mounts on this agent |
| `-t, --totp <CODE>` | — | — | TOTP code for registration (if required by server policy) |

### Example

```bash
# Basic agent connection
roci agent --server ws://roci.example.com:8080/ws/agent --volume-base /data

# With TOTP authentication
roci agent --server ws://roci.example.com:8080/ws/agent --volume-base /data --totp 123456
```

### Docker

```bash
docker run -d \
  --name roci-agent \
  --restart unless-stopped \
  -v /var/run/docker.sock:/var/run/docker.sock \
  -v /opt/roci/data:/data \
  ghcr.io/a8n-tools/roci:latest agent \
  --server ws://your-roci-server:8080/ws/agent \
  --volume-base /data
```

### Security: Volume Base Path

The `--volume-base` path is critical for security:

- All container volume mounts are validated against this path
- Prevents path traversal attacks (e.g., `../../etc/passwd`)
- Blocks symlink attacks
- Containers can only access files within this directory

**Best Practice**: Use a dedicated directory for ROCI-managed volumes:

```bash
mkdir -p /opt/roci/data
chmod 755 /opt/roci/data
```

## Approval Policies

Policies control how agent registration requests are handled. They are configured via the REST API or Web UI, not command-line options.

### Policy Match Types

Policies are evaluated in priority order (lower number = higher priority). The first matching policy determines the action.

#### CIDR Network Match

Match agents by IP address range:

```json
{
  "name": "Allow local network",
  "priority": 10,
  "match_type": {
    "type": "cidr",
    "network": "192.168.1.0/24"
  },
  "action": "approve"
}
```

#### Reverse DNS Match

Match agents by reverse DNS lookup (supports wildcards):

```json
{
  "name": "Allow internal hosts",
  "priority": 20,
  "match_type": {
    "type": "reverse_dns",
    "pattern": "*.internal.corp.com"
  },
  "action": "approve"
}
```

#### TOTP Authentication

Match if agent provides a valid TOTP code:

```json
{
  "name": "TOTP authentication",
  "priority": 30,
  "match_type": {
    "type": "totp"
  },
  "action": "approve"
}
```

#### Time Window

Match during a limited time period (useful for provisioning windows):

```json
{
  "name": "24-hour provisioning window",
  "priority": 40,
  "match_type": {
    "type": "time_window",
    "seconds": 86400
  },
  "action": "approve"
}
```

#### Catch-All

Match any registration request (typically used as the lowest priority default):

```json
{
  "name": "Default: require approval",
  "priority": 999,
  "match_type": {
    "type": "any"
  },
  "action": "pending"
}
```

### Policy Actions

| Action | Description |
|--------|-------------|
| `approve` | Automatically approve the agent |
| `reject` | Reject the registration request |
| `pending` | Hold for manual approval |

### Example Policy Configuration

A typical policy configuration might look like:

1. **Priority 10**: Auto-approve agents from trusted internal network (CIDR)
2. **Priority 20**: Auto-approve agents with valid TOTP codes
3. **Priority 30**: Reject agents from known bad networks (CIDR)
4. **Priority 999**: Default to pending for manual review

## Database Configuration

ROCI uses PostgreSQL 13+ for persistent storage.

### Connection String Format

```
postgres://username:password@host:port/database
```

### Required PostgreSQL Extensions

ROCI requires the `uuid-ossp` or `pgcrypto` extension for UUID generation. These are typically available by default.

### Example Docker Compose for PostgreSQL

```yaml
services:
  postgres:
    image: postgres:17-alpine
    environment:
      POSTGRES_USER: roci
      POSTGRES_PASSWORD: your-secure-password
      POSTGRES_DB: roci
    volumes:
      - postgres_data:/var/lib/postgresql/data
    ports:
      - "5432:5432"

volumes:
  postgres_data:
```

## Logging Configuration

ROCI uses the `tracing` crate for structured logging. Control log levels with `RUST_LOG`:

```bash
# Show only errors
RUST_LOG=error roci server

# Show info and above (default)
RUST_LOG=info roci server

# Debug mode for troubleshooting
RUST_LOG=debug roci server

# Trace mode (very verbose)
RUST_LOG=trace roci server

# Module-specific logging
RUST_LOG=roci::agent=debug,roci::server=info roci server
```

## TLS Configuration

For production deployments, place ROCI behind a reverse proxy (e.g., nginx, Caddy, Traefik) that handles TLS termination.

### Example: nginx Reverse Proxy

```nginx
server {
    listen 443 ssl http2;
    server_name roci.example.com;

    ssl_certificate /etc/letsencrypt/live/roci.example.com/fullchain.pem;
    ssl_certificate_key /etc/letsencrypt/live/roci.example.com/privkey.pem;

    location / {
        proxy_pass http://127.0.0.1:8080;
        proxy_http_version 1.1;
        proxy_set_header Upgrade $http_upgrade;
        proxy_set_header Connection "upgrade";
        proxy_set_header Host $host;
        proxy_set_header X-Real-IP $remote_addr;
    }

    location /ws/ {
        proxy_pass http://127.0.0.1:8080;
        proxy_http_version 1.1;
        proxy_set_header Upgrade $http_upgrade;
        proxy_set_header Connection "upgrade";
        proxy_read_timeout 86400;
    }
}
```

### Agent TLS Connection

When connecting agents to a TLS-enabled server:

```bash
roci agent \
  --server wss://roci.example.com/ws/agent \
  --volume-base /data
```

Note the `wss://` scheme for secure WebSocket connections.
