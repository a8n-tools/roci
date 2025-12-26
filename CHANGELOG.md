# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2024-12-26

### Added

- **Bootstrap Mode**: Web-based setup wizard for deploying the complete ROCI stack
  - Domain configuration
  - Admin credential setup
  - TOTP authentication configuration
  - Automatic PostgreSQL, Infisical, and ROCI server deployment

- **Server Mode**: Central management component
  - Web UI with dashboard, agents, applications, and settings views
  - REST API at `/api/v1/*` for programmatic access
  - WebSocket handler at `/ws/agent` for real-time agent communication
  - Session-based authentication
  - Health check endpoints

- **Agent Mode**: Docker host management
  - WebSocket connection to ROCI server with automatic reconnection
  - Container discovery and reporting via heartbeats
  - Docker Compose deployment, start, stop, and removal operations
  - Volume path validation for security
  - Command execution with result reporting

- **Policy-Based Agent Approval**: Flexible agent registration policies
  - CIDR network matching
  - Reverse DNS pattern matching
  - TOTP code validation
  - Time window-based approval
  - Manual approval workflow

- **Application Management**
  - Docker Compose YAML storage and deployment
  - Agent assignment for applications
  - Lifecycle management (deploy, start, stop, restart, delete)
  - Status tracking and monitoring

- **Nickel Template Support**
  - Type-safe configuration templates
  - Variable and secret injection
  - Compose YAML validation

- **Infisical Integration**
  - Secure secrets management
  - Application definition storage
  - Universal Auth authentication

- **Security Features**
  - mTLS support for agent communication
  - Certificate Authority for agent certificates
  - Volume path validation to prevent container escape
  - TLS/HTTPS support via reverse proxy

- **Database**
  - PostgreSQL 13+ support
  - SQLx migrations
  - Repository pattern for data access

- **Docker Support**
  - Single multi-stage Dockerfile
  - All three modes in one container image
  - GitHub Actions CI/CD pipeline
  - Container health checks

- **Documentation**
  - README with quick start guide
  - Architecture documentation
  - Configuration guide
  - REST API reference

### Technical Details

- Built with Rust and Tokio async runtime
- Actix-web for HTTP server
- Askama for compile-time templates
- Bollard for Docker API
- WebSocket communication via tokio-tungstenite
