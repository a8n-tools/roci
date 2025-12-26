use std::path::PathBuf;

/// Configuration for bootstrap mode
#[derive(Debug, Clone)]
pub struct BootstrapConfig {
    /// Port to run the bootstrap web wizard on
    pub port: u16,
}

impl Default for BootstrapConfig {
    fn default() -> Self {
        Self { port: 8888 }
    }
}

/// Configuration for server mode
#[derive(Debug, Clone)]
pub struct ServerConfig {
    /// Port to run the server on
    pub port: u16,
    /// Database URL for PostgreSQL connection
    pub database_url: String,
    /// Enable embedded agent for managing containers on localhost
    pub embedded_agent: bool,
    /// Volume base path for embedded agent (only used if embedded_agent is true)
    pub volume_base: Option<PathBuf>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            port: 8080,
            database_url: "postgres://roci:roci@localhost:5432/roci".to_string(),
            embedded_agent: false,
            volume_base: None,
        }
    }
}

impl ServerConfig {
    /// Create a new ServerConfig with the specified values.
    pub fn new(port: u16, database_url: String) -> Self {
        Self {
            port,
            database_url,
            embedded_agent: false,
            volume_base: None,
        }
    }

    /// Enable the embedded agent with the given volume base path.
    pub fn with_embedded_agent(mut self, volume_base: PathBuf) -> Self {
        self.embedded_agent = true;
        self.volume_base = Some(volume_base);
        self
    }
}

/// Configuration for agent mode
#[derive(Debug, Clone)]
pub struct AgentConfig {
    /// URL of the ROCI server to connect to
    pub server_url: String,

    /// Base path for volume mounts on this agent
    pub volume_base: PathBuf,

    /// Optional TOTP code for registration
    pub totp: Option<String>,
}
