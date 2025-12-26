# Build stage - use latest stable Rust based on Debian Trixie
FROM rust:latest AS builder

WORKDIR /app

# Copy manifests first for dependency caching
COPY Cargo.toml Cargo.lock ./

# Create dummy src to cache dependencies
RUN mkdir src && echo "fn main() {}" > src/main.rs && \
    mkdir -p src/agent src/bootstrap src/db src/docker src/infisical \
    src/security src/server src/templates src/types && \
    touch src/lib.rs src/cli.rs src/config.rs src/error.rs \
    src/agent/mod.rs src/bootstrap/mod.rs src/db/mod.rs src/docker/mod.rs \
    src/infisical/mod.rs src/security/mod.rs src/server/mod.rs \
    src/templates/mod.rs src/types/mod.rs

# Build dependencies only
RUN cargo build --release && rm -rf src

# Copy real source code
COPY src ./src
COPY templates ./templates
COPY migrations ./migrations

# Rebuild with actual source (touch to update timestamps)
RUN touch src/main.rs src/lib.rs && cargo build --release

# Runtime stage - use matching Debian version for glibc compatibility
# rust:latest is based on Debian Trixie (testing), so we use that
FROM debian:trixie-slim

# Install runtime dependencies:
# - ca-certificates: for HTTPS connections
# - curl: for downloading docker-compose
# - docker.io: Docker CLI for container management
# - libssl3: For TLS support
RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates \
    curl \
    docker.io \
    libssl3 \
    && rm -rf /var/lib/apt/lists/* \
    && apt-get clean

# Install docker-compose v2 standalone
RUN COMPOSE_VERSION=$(curl -s https://api.github.com/repos/docker/compose/releases/latest | grep '"tag_name"' | cut -d'"' -f4) \
    && curl -SL "https://github.com/docker/compose/releases/download/${COMPOSE_VERSION}/docker-compose-linux-x86_64" -o /usr/local/bin/docker-compose \
    && chmod +x /usr/local/bin/docker-compose \
    && ln -s /usr/local/bin/docker-compose /usr/bin/docker-compose

# Create non-root user for running the application
RUN groupadd -r roci && useradd -r -g roci roci

# Copy binary from builder
COPY --from=builder /app/target/release/roci /usr/local/bin/roci

# Copy templates directory (needed for bootstrap and web UI)
COPY --from=builder /app/templates /app/templates

# Copy migrations (needed for database setup)
COPY --from=builder /app/migrations /app/migrations

# Set working directory
WORKDIR /app

# Set environment variables
ENV RUST_LOG=info
ENV ROCI_TEMPLATES_DIR=/app/templates

# Expose common ports
# 8888 - Bootstrap wizard
# 8080 - Server API and Web UI
EXPOSE 8888 8080

# Health check for server mode
HEALTHCHECK --interval=30s --timeout=10s --start-period=5s --retries=3 \
    CMD ["/usr/local/bin/roci", "--help"] || exit 1

# Default entrypoint
ENTRYPOINT ["/usr/local/bin/roci"]

# Default command shows help
CMD ["--help"]
