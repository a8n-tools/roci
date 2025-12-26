//! Server connection handling for the agent.
//!
//! Manages WebSocket connection to the ROCI server with automatic reconnection
//! and mTLS authentication.

use std::sync::Arc;
use std::time::Duration;

use futures::{SinkExt, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, Mutex};
use tokio_tungstenite::{connect_async, tungstenite::Message};
use tracing::{debug, error, info, warn};

use crate::error::RociError;
use crate::security::{generate_csr, AgentCertificate, CredentialManager, CsrResult};

use super::discovery::DiscoveryResult;
use super::executor::{AgentCommand, CommandResult};

/// Type alias for the WebSocket sender to reduce complexity.
type WsSender = Arc<
    Mutex<
        futures::stream::SplitSink<
            tokio_tungstenite::WebSocketStream<
                tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
            >,
            Message,
        >,
    >,
>;

/// Messages sent from the agent to the server.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AgentMessage {
    /// Registration request.
    RegistrationRequest {
        hostname: String,
        ip_address: String,
        volume_base: String,
        totp: Option<String>,
        /// Certificate Signing Request (CSR) in PEM format.
        csr: Option<String>,
        containers: Vec<ContainerInfo>,
    },
    /// Heartbeat with current state.
    Heartbeat { containers: Vec<ContainerInfo> },
    /// Command execution result.
    CommandResult {
        command_id: String,
        success: bool,
        message: String,
        stdout: Option<String>,
        stderr: Option<String>,
    },
}

/// Container info sent to the server.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ContainerInfo {
    pub id: String,
    pub name: String,
    pub image: String,
    pub state: String,
    pub status: String,
    pub managed: bool,
    pub project: Option<String>,
}

/// Messages received from the server.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    /// Registration approved.
    RegistrationApproved {
        agent_id: String,
        /// Signed certificate in PEM format.
        certificate: Option<String>,
        /// CA certificate in PEM format.
        ca_certificate: Option<String>,
    },
    /// Registration is pending approval.
    RegistrationPending,
    /// Registration rejected.
    RegistrationRejected { reason: String },
    /// Agent approved (after pending).
    AgentApproved {
        agent_id: String,
        /// Signed certificate in PEM format.
        certificate: Option<String>,
        /// CA certificate in PEM format.
        ca_certificate: Option<String>,
    },
    /// Command to execute.
    Command {
        id: String,
        #[serde(flatten)]
        command: AgentCommand,
    },
    /// Heartbeat acknowledgment.
    HeartbeatAck,
    /// Server is closing connection.
    Disconnect { reason: String },
}

/// Connection state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionState {
    Disconnected,
    Connecting,
    Connected,
    PendingApproval,
}

/// Registration response.
#[derive(Debug, Clone)]
pub enum RegistrationResponse {
    Approved {
        agent_id: String,
        certificate: Option<String>,
        ca_certificate: Option<String>,
    },
    Pending,
}

/// Server connection manager.
pub struct ServerConnection {
    /// Server URL.
    server_url: String,
    /// TOTP code for registration.
    totp: Option<String>,
    /// Volume base path.
    volume_base: String,
    /// Connection state.
    state: ConnectionState,
    /// Agent ID (set after approval).
    agent_id: Option<String>,
    /// Pending CSR result (key pair and CSR).
    pending_csr: Option<CsrResult>,
    /// Agent certificate (after approval).
    certificate: Option<AgentCertificate>,
    /// Credential manager for saving/loading credentials.
    credential_manager: CredentialManager,
    /// WebSocket sender (wrapped in `Arc<Mutex>` for sharing).
    ws_sender: Option<WsSender>,
    /// Incoming message receiver.
    message_rx: Option<mpsc::Receiver<ServerMessage>>,
}

impl ServerConnection {
    /// Create a new server connection.
    pub fn new(server_url: String, totp: Option<String>) -> Self {
        let credential_manager = CredentialManager::for_agent();

        // Try to load existing credentials
        let certificate = credential_manager.load_credentials().ok();

        Self {
            server_url,
            totp,
            volume_base: String::new(),
            state: ConnectionState::Disconnected,
            agent_id: None,
            pending_csr: None,
            certificate,
            credential_manager,
            ws_sender: None,
            message_rx: None,
        }
    }

    /// Check if we have valid credentials.
    pub fn has_credentials(&self) -> bool {
        self.certificate.is_some()
    }

    /// Get the agent certificate if available.
    pub fn certificate(&self) -> Option<&AgentCertificate> {
        self.certificate.as_ref()
    }

    /// Set the volume base path.
    pub fn set_volume_base(&mut self, volume_base: String) {
        self.volume_base = volume_base;
    }

    /// Get the current connection state.
    pub fn state(&self) -> &ConnectionState {
        &self.state
    }

    /// Check if the agent is pending approval.
    pub fn is_pending_approval(&self) -> bool {
        self.state == ConnectionState::PendingApproval
    }

    /// Get the agent ID if approved.
    pub fn agent_id(&self) -> Option<&str> {
        self.agent_id.as_deref()
    }

    /// Connect to the server with automatic retry.
    pub async fn connect(&mut self) -> Result<(), RociError> {
        self.state = ConnectionState::Connecting;

        let ws_url = format!(
            "{}/ws/agent",
            self.server_url
                .replace("http://", "ws://")
                .replace("https://", "wss://")
        );

        info!("Connecting to {}", ws_url);

        loop {
            match connect_async(&ws_url).await {
                Ok((ws_stream, response)) => {
                    info!("Connected to server (status: {})", response.status());

                    // Split the stream
                    let (write, read) = ws_stream.split();

                    // Store the sender
                    self.ws_sender = Some(Arc::new(Mutex::new(write)));

                    // Create channel for incoming messages
                    let (tx, rx) = mpsc::channel(32);
                    self.message_rx = Some(rx);

                    // Spawn task to read from WebSocket
                    tokio::spawn(Self::read_loop(read, tx));

                    self.state = ConnectionState::Connected;
                    return Ok(());
                }
                Err(e) => {
                    warn!("Connection failed: {}, retrying in 5s", e);
                    tokio::time::sleep(Duration::from_secs(5)).await;
                }
            }
        }
    }

    /// Read loop that forwards messages to the channel.
    async fn read_loop(
        mut read: futures::stream::SplitStream<
            tokio_tungstenite::WebSocketStream<
                tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>,
            >,
        >,
        tx: mpsc::Sender<ServerMessage>,
    ) {
        while let Some(msg_result) = read.next().await {
            match msg_result {
                Ok(Message::Text(text)) => match serde_json::from_str::<ServerMessage>(&text) {
                    Ok(msg) => {
                        debug!("Received server message: {:?}", msg);
                        if tx.send(msg).await.is_err() {
                            debug!("Message receiver dropped, stopping read loop");
                            break;
                        }
                    }
                    Err(e) => {
                        warn!("Failed to parse server message: {} - {}", e, text);
                    }
                },
                Ok(Message::Close(frame)) => {
                    info!("Server closed connection: {:?}", frame);
                    break;
                }
                Ok(Message::Ping(data)) => {
                    debug!("Received ping: {:?}", data);
                    // Pong is handled automatically by tungstenite
                }
                Ok(Message::Pong(_)) => {
                    debug!("Received pong");
                }
                Ok(_) => {
                    // Binary or other message types - ignore
                }
                Err(e) => {
                    error!("WebSocket error: {}", e);
                    break;
                }
            }
        }
    }

    /// Send a message to the server.
    async fn send(&self, msg: AgentMessage) -> Result<(), RociError> {
        let sender = self
            .ws_sender
            .as_ref()
            .ok_or_else(|| RociError::Connection("Not connected".to_string()))?;

        let json = serde_json::to_string(&msg)
            .map_err(|e| RociError::Connection(format!("Failed to serialize message: {}", e)))?;

        let mut sender = sender.lock().await;
        sender
            .send(Message::Text(json))
            .await
            .map_err(|e| RociError::Connection(format!("Failed to send message: {}", e)))?;

        Ok(())
    }

    /// Receive the next message from the server.
    async fn recv(&mut self) -> Option<ServerMessage> {
        if let Some(ref mut rx) = self.message_rx {
            rx.recv().await
        } else {
            None
        }
    }

    /// Receive a message with timeout.
    async fn recv_timeout(
        &mut self,
        timeout: Duration,
    ) -> Result<Option<ServerMessage>, RociError> {
        if let Some(ref mut rx) = self.message_rx {
            match tokio::time::timeout(timeout, rx.recv()).await {
                Ok(msg) => Ok(msg),
                Err(_) => Ok(None), // Timeout
            }
        } else {
            Err(RociError::Connection("Not connected".to_string()))
        }
    }

    /// Reconnect to the server after a disconnect.
    pub async fn reconnect(&mut self) -> Result<(), RociError> {
        warn!("Attempting to reconnect...");

        // Clean up existing connection
        self.ws_sender = None;
        self.message_rx = None;
        self.state = ConnectionState::Disconnected;

        let mut attempts = 0;
        let max_attempts = 10;
        let base_delay = Duration::from_secs(1);

        while attempts < max_attempts {
            attempts += 1;
            let delay = base_delay * 2u32.pow((attempts - 1).min(5));

            info!(
                "Reconnection attempt {} of {} (delay: {:?})",
                attempts, max_attempts, delay
            );
            tokio::time::sleep(delay).await;

            let ws_url = format!(
                "{}/ws/agent",
                self.server_url
                    .replace("http://", "ws://")
                    .replace("https://", "wss://")
            );

            match connect_async(&ws_url).await {
                Ok((ws_stream, _)) => {
                    info!("Reconnected successfully");

                    let (write, read) = ws_stream.split();
                    self.ws_sender = Some(Arc::new(Mutex::new(write)));

                    let (tx, rx) = mpsc::channel(32);
                    self.message_rx = Some(rx);

                    tokio::spawn(Self::read_loop(read, tx));

                    self.state = ConnectionState::Connected;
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
    pub async fn register(
        &mut self,
        discovery: &DiscoveryResult,
    ) -> Result<RegistrationResponse, RociError> {
        info!(
            "Registering with server ({} containers)",
            discovery.containers.len()
        );

        // Get hostname
        let hostname = hostname::get()
            .map_err(|e| RociError::Connection(format!("Failed to get hostname: {}", e)))?
            .to_string_lossy()
            .to_string();

        // Get local IP
        let ip_address = get_local_ip().unwrap_or_else(|_| "unknown".to_string());

        // Generate CSR for certificate request
        let csr_result = generate_csr(&hostname)?;
        let csr_pem = csr_result.csr_pem.clone();

        // Store the CSR result so we can use the key pair later
        self.pending_csr = Some(csr_result);

        // Convert containers to ContainerInfo
        let containers: Vec<ContainerInfo> = discovery
            .containers
            .iter()
            .map(|c| ContainerInfo {
                id: c.id.to_string(),
                name: c.name.clone(),
                image: c.image.clone(),
                state: format!("{:?}", c.state),
                status: format!("{:?}", c.state),
                managed: c.compose_project.is_some(),
                project: c.compose_project.clone(),
            })
            .collect();

        // Send registration request with CSR
        let request = AgentMessage::RegistrationRequest {
            hostname,
            ip_address,
            volume_base: self.volume_base.clone(),
            totp: self.totp.clone(),
            csr: Some(csr_pem),
            containers,
        };

        self.send(request).await?;

        // Wait for response
        match self.recv_timeout(Duration::from_secs(30)).await? {
            Some(ServerMessage::RegistrationApproved {
                agent_id,
                certificate,
                ca_certificate,
            }) => {
                info!("Registration approved, agent_id: {}", agent_id);
                self.agent_id = Some(agent_id.clone());
                self.state = ConnectionState::Connected;

                // Save credentials if we received a certificate
                if let Some(ref cert_pem) = certificate {
                    self.save_credentials(cert_pem, ca_certificate.as_deref())?;
                }

                Ok(RegistrationResponse::Approved {
                    agent_id,
                    certificate,
                    ca_certificate,
                })
            }
            Some(ServerMessage::RegistrationPending) => {
                info!("Registration pending approval");
                self.state = ConnectionState::PendingApproval;
                Ok(RegistrationResponse::Pending)
            }
            Some(ServerMessage::RegistrationRejected { reason }) => {
                error!("Registration rejected: {}", reason);
                // Clear pending CSR
                self.pending_csr = None;
                Err(RociError::RegistrationRejected(reason))
            }
            Some(other) => {
                error!("Unexpected response during registration: {:?}", other);
                Err(RociError::UnexpectedMessage)
            }
            None => {
                error!("Timeout waiting for registration response");
                Err(RociError::Connection("Registration timeout".to_string()))
            }
        }
    }

    /// Save credentials received from the server.
    fn save_credentials(
        &mut self,
        cert_pem: &str,
        ca_cert_pem: Option<&str>,
    ) -> Result<(), RociError> {
        // We need the pending CSR to get the private key
        let csr_result = self.pending_csr.take().ok_or_else(|| {
            RociError::Certificate("No pending CSR - cannot save credentials".to_string())
        })?;

        let key_pem = &csr_result.private_key_pem;

        // Save credentials to disk
        self.credential_manager
            .save_credentials(key_pem, cert_pem)?;

        // Save CA certificate if provided
        if let Some(ca_pem) = ca_cert_pem {
            self.credential_manager.save_ca_cert(ca_pem)?;
        }

        // Update our certificate
        let fingerprint = crate::security::fingerprint(cert_pem)?;
        self.certificate = Some(AgentCertificate {
            private_key_pem: key_pem.clone(),
            certificate_pem: cert_pem.to_string(),
            fingerprint,
        });

        info!("Credentials saved successfully");

        Ok(())
    }

    /// Wait for approval from the server.
    pub async fn wait_for_approval(&mut self) -> Result<String, RociError> {
        info!("Waiting for approval...");

        loop {
            match self.recv().await {
                Some(ServerMessage::AgentApproved {
                    agent_id,
                    certificate,
                    ca_certificate,
                }) => {
                    info!("Agent approved with ID: {}", agent_id);
                    self.agent_id = Some(agent_id.clone());
                    self.state = ConnectionState::Connected;

                    // Save credentials if we received a certificate
                    if let Some(ref cert_pem) = certificate {
                        self.save_credentials(cert_pem, ca_certificate.as_deref())?;
                    }

                    return Ok(agent_id);
                }
                Some(ServerMessage::RegistrationRejected { reason }) => {
                    error!("Registration rejected: {}", reason);
                    self.pending_csr = None;
                    return Err(RociError::RegistrationRejected(reason));
                }
                Some(ServerMessage::Disconnect { reason }) => {
                    error!("Server disconnected: {}", reason);
                    return Err(RociError::Connection(format!(
                        "Server disconnected: {}",
                        reason
                    )));
                }
                Some(other) => {
                    debug!("Ignoring message while waiting for approval: {:?}", other);
                }
                None => {
                    return Err(RociError::Connection(
                        "Connection closed while waiting for approval".to_string(),
                    ));
                }
            }
        }
    }

    /// Send a heartbeat with current container state.
    pub async fn heartbeat(&self, discovery: &DiscoveryResult) -> Result<(), RociError> {
        debug!(
            "Sending heartbeat ({} containers)",
            discovery.containers.len()
        );

        let containers: Vec<ContainerInfo> = discovery
            .containers
            .iter()
            .map(|c| ContainerInfo {
                id: c.id.to_string(),
                name: c.name.clone(),
                image: c.image.clone(),
                state: format!("{:?}", c.state),
                status: format!("{:?}", c.state),
                managed: c.compose_project.is_some(),
                project: c.compose_project.clone(),
            })
            .collect();

        self.send(AgentMessage::Heartbeat { containers }).await
    }

    /// Receive a command from the server.
    pub async fn recv_command(&mut self) -> Result<Option<(String, AgentCommand)>, RociError> {
        match self.recv_timeout(Duration::from_secs(1)).await? {
            Some(ServerMessage::Command { id, command }) => Ok(Some((id, command))),
            Some(ServerMessage::HeartbeatAck) => {
                debug!("Received heartbeat ack");
                Ok(None)
            }
            Some(ServerMessage::Disconnect { reason }) => {
                warn!("Server requested disconnect: {}", reason);
                Err(RociError::Connection(format!(
                    "Server disconnected: {}",
                    reason
                )))
            }
            Some(other) => {
                debug!("Ignoring message: {:?}", other);
                Ok(None)
            }
            None => Ok(None), // Timeout, no message
        }
    }

    /// Send a command result back to the server.
    pub async fn send_result(
        &self,
        command_id: String,
        result: CommandResult,
    ) -> Result<(), RociError> {
        debug!(
            "Sending command result for {}: {:?}",
            command_id, result.success
        );

        self.send(AgentMessage::CommandResult {
            command_id,
            success: result.success,
            message: result.message,
            stdout: result.stdout,
            stderr: result.stderr,
        })
        .await
    }
}

/// Get the local IP address.
fn get_local_ip() -> Result<String, RociError> {
    use std::net::UdpSocket;

    // Create a UDP socket and "connect" to an external address
    // This doesn't actually send any data, but allows us to get the local IP
    let socket = UdpSocket::bind("0.0.0.0:0")
        .map_err(|e| RociError::Connection(format!("Failed to bind socket: {}", e)))?;

    socket
        .connect("8.8.8.8:80")
        .map_err(|e| RociError::Connection(format!("Failed to connect socket: {}", e)))?;

    let local_addr = socket
        .local_addr()
        .map_err(|e| RociError::Connection(format!("Failed to get local addr: {}", e)))?;

    Ok(local_addr.ip().to_string())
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

    #[test]
    fn test_agent_message_serialization() {
        let msg = AgentMessage::Heartbeat {
            containers: vec![ContainerInfo {
                id: "abc123".to_string(),
                name: "test".to_string(),
                image: "nginx:latest".to_string(),
                state: "Running".to_string(),
                status: "Up 5 hours".to_string(),
                managed: true,
                project: Some("myproject".to_string()),
            }],
        };

        let json = serde_json::to_string(&msg).unwrap();
        assert!(json.contains("\"type\":\"heartbeat\""));
        assert!(json.contains("\"containers\""));
    }

    #[test]
    fn test_server_message_deserialization() {
        let json = r#"{"type":"registration_approved","agent_id":"agent-123","certificate":null,"ca_certificate":null}"#;
        let msg: ServerMessage = serde_json::from_str(json).unwrap();

        match msg {
            ServerMessage::RegistrationApproved {
                agent_id,
                certificate,
                ca_certificate,
            } => {
                assert_eq!(agent_id, "agent-123");
                assert!(certificate.is_none());
                assert!(ca_certificate.is_none());
            }
            _ => panic!("Wrong message type"),
        }
    }

    #[test]
    fn test_registration_request_with_csr() {
        let msg = AgentMessage::RegistrationRequest {
            hostname: "test-host".to_string(),
            ip_address: "192.168.1.1".to_string(),
            volume_base: "/data".to_string(),
            totp: Some("123456".to_string()),
            csr: Some(
                "-----BEGIN CERTIFICATE REQUEST-----\ntest\n-----END CERTIFICATE REQUEST-----"
                    .to_string(),
            ),
            containers: vec![],
        };

        let json = serde_json::to_string(&msg).unwrap();
        assert!(json.contains("\"type\":\"registration_request\""));
        assert!(json.contains("\"csr\""));
        assert!(json.contains("CERTIFICATE REQUEST"));
    }

    #[test]
    fn test_get_local_ip() {
        // This may fail in some test environments without network access
        let result = get_local_ip();
        // Just check it doesn't panic, the result depends on the environment
        if let Ok(ip) = result {
            assert!(!ip.is_empty());
        }
    }
}
