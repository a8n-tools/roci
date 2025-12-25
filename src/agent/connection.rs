//! Server connection handling for the agent.
//!
//! Manages WebSocket connection to the ROCI server.

use std::time::Duration;

use tokio::sync::mpsc;
use tracing::{debug, info, warn};

use crate::error::RociError;

use super::discovery::DiscoveryResult;
use super::executor::{AgentCommand, CommandResult};

/// Connection state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionState {
    Disconnected,
    Connecting,
    Connected,
    PendingApproval,
}

/// Server connection manager.
pub struct ServerConnection {
    /// Server URL.
    server_url: String,
    /// TOTP code for registration.
    totp: Option<String>,
    /// Connection state.
    state: ConnectionState,
    /// Command receiver channel.
    command_rx: Option<mpsc::Receiver<AgentCommand>>,
    /// Command sender (held by the connection task).
    _command_tx: Option<mpsc::Sender<AgentCommand>>,
}

impl ServerConnection {
    /// Create a new server connection.
    pub fn new(server_url: String, totp: Option<String>) -> Self {
        Self {
            server_url,
            totp,
            state: ConnectionState::Disconnected,
            command_rx: None,
            _command_tx: None,
        }
    }

    /// Get the current connection state.
    pub fn state(&self) -> &ConnectionState {
        &self.state
    }

    /// Check if the agent is pending approval.
    pub fn is_pending_approval(&self) -> bool {
        self.state == ConnectionState::PendingApproval
    }

    /// Connect to the server.
    pub async fn connect(&mut self) -> Result<(), RociError> {
        self.state = ConnectionState::Connecting;
        info!("Connecting to {}", self.server_url);

        // TODO: Implement actual WebSocket connection
        // For now, simulate a successful connection
        tokio::time::sleep(Duration::from_millis(100)).await;

        // Create command channel
        let (tx, rx) = mpsc::channel(32);
        self.command_rx = Some(rx);
        self._command_tx = Some(tx);

        self.state = ConnectionState::Connected;
        debug!("Connection established");

        Ok(())
    }

    /// Reconnect to the server after a disconnect.
    pub async fn reconnect(&mut self) -> Result<(), RociError> {
        warn!("Attempting to reconnect...");

        let mut attempts = 0;
        let max_attempts = 5;
        let base_delay = Duration::from_secs(1);

        while attempts < max_attempts {
            attempts += 1;
            let delay = base_delay * 2u32.pow(attempts - 1);

            info!("Reconnection attempt {} of {} (delay: {:?})", attempts, max_attempts, delay);
            tokio::time::sleep(delay).await;

            match self.connect().await {
                Ok(_) => {
                    info!("Reconnected successfully");
                    return Ok(());
                }
                Err(e) => {
                    warn!("Reconnection attempt {} failed: {}", attempts, e);
                }
            }
        }

        Err(RociError::Connection(format!(
            "Failed to reconnect after {} attempts",
            max_attempts
        )))
    }

    /// Register with the server.
    pub async fn register(&mut self, discovery: &DiscoveryResult) -> Result<(), RociError> {
        info!(
            "Registering with server ({} containers)",
            discovery.containers.len()
        );

        // TODO: Implement actual registration
        // This would send:
        // - Hostname
        // - IP addresses
        // - TOTP code if provided
        // - Initial container state

        if self.totp.is_some() {
            debug!("Registration includes TOTP code");
        }

        // Simulate registration response
        // In reality, the server might respond with "pending approval"
        tokio::time::sleep(Duration::from_millis(50)).await;

        Ok(())
    }

    /// Wait for approval from the server.
    pub async fn wait_for_approval(&mut self) -> Result<(), RociError> {
        info!("Waiting for approval...");

        // TODO: Implement actual approval waiting
        // This would poll or wait for a WebSocket message

        // Simulate approval after a short wait
        tokio::time::sleep(Duration::from_secs(1)).await;
        self.state = ConnectionState::Connected;

        Ok(())
    }

    /// Send a heartbeat with current container state.
    pub async fn heartbeat(&mut self, discovery: &DiscoveryResult) -> Result<(), RociError> {
        debug!(
            "Sending heartbeat ({} containers)",
            discovery.containers.len()
        );

        // TODO: Implement actual heartbeat
        // This would send container state to the server

        Ok(())
    }

    /// Receive a command from the server.
    pub async fn recv_command(&mut self) -> Result<Option<AgentCommand>, RociError> {
        if let Some(ref mut rx) = self.command_rx {
            // Non-blocking receive with timeout
            match tokio::time::timeout(Duration::from_secs(1), rx.recv()).await {
                Ok(Some(cmd)) => Ok(Some(cmd)),
                Ok(None) => Ok(None), // Channel closed
                Err(_) => Ok(None),   // Timeout, no command
            }
        } else {
            Err(RociError::Connection("Not connected".to_string()))
        }
    }

    /// Send a command result back to the server.
    pub async fn send_result(&mut self, result: CommandResult) -> Result<(), RociError> {
        debug!("Sending command result: {:?}", result.success);

        // TODO: Implement actual result sending

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_connection_state() {
        let conn = ServerConnection::new("ws://localhost:8080".to_string(), None);
        assert_eq!(*conn.state(), ConnectionState::Disconnected);
        assert!(!conn.is_pending_approval());
    }

    #[tokio::test]
    async fn test_connect() {
        let mut conn = ServerConnection::new("ws://localhost:8080".to_string(), None);
        let result = conn.connect().await;
        assert!(result.is_ok());
        assert_eq!(*conn.state(), ConnectionState::Connected);
    }
}
