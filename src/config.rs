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
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self { port: 8080 }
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
