//! WebSocket session management for agent connections.

use actix_web::web;
use actix_ws::{CloseCode, CloseReason, Message, Session};
use tokio::sync::mpsc;
use tokio_stream::StreamExt;
use tracing::{debug, error, info, warn};
use uuid::Uuid;

use crate::db::CreateAgent;
use crate::server::state::AppState;
use crate::types::{Agent, AgentId, AgentMessage, AgentStatus, ServerMessage};

/// An active WebSocket session with an agent.
pub struct AgentSession {
    /// The agent's ID (assigned after registration)
    agent_id: Option<AgentId>,
    /// The WebSocket session for sending messages
    session: Session,
    /// Stream of incoming messages from the agent
    msg_stream: actix_ws::MessageStream,
    /// Channel to receive messages from the server to send to the agent
    server_rx: mpsc::Receiver<ServerMessage>,
    /// Server to send back to the server
    server_tx: mpsc::Sender<ServerMessage>,
    /// Shared application state
    state: web::Data<AppState>,
}

impl AgentSession {
    /// Create a new agent session.
    pub fn new(
        session: Session,
        msg_stream: actix_ws::MessageStream,
        server_rx: mpsc::Receiver<ServerMessage>,
        server_tx: mpsc::Sender<ServerMessage>,
        state: web::Data<AppState>,
    ) -> Self {
        Self {
            agent_id: None,
            session,
            msg_stream,
            server_rx,
            server_tx,
            state,
        }
    }

    /// Run the session event loop.
    ///
    /// This processes messages from both the agent (via WebSocket) and
    /// the server (via the mpsc channel) until the connection closes.
    pub async fn run(mut self) {
        info!("New agent WebSocket session started");

        loop {
            tokio::select! {
                // Messages from the agent via WebSocket
                msg_result = self.msg_stream.next() => {
                    match msg_result {
                        Some(Ok(msg)) => {
                            if !self.handle_ws_message(msg).await {
                                break;
                            }
                        }
                        Some(Err(e)) => {
                            error!("WebSocket error: {}", e);
                            break;
                        }
                        None => {
                            debug!("WebSocket stream ended");
                            break;
                        }
                    }
                }
                // Messages from the server to send to the agent
                Some(server_msg) = self.server_rx.recv() => {
                    if !self.send_to_agent(server_msg).await {
                        break;
                    }
                }
            }
        }

        self.handle_disconnect().await;
    }

    /// Handle an incoming WebSocket message.
    ///
    /// Returns `false` if the session should be terminated.
    async fn handle_ws_message(&mut self, msg: Message) -> bool {
        match msg {
            Message::Text(text) => {
                match serde_json::from_str::<AgentMessage>(&text) {
                    Ok(agent_msg) => {
                        self.process_agent_message(agent_msg).await;
                    }
                    Err(e) => {
                        warn!("Failed to parse agent message: {}", e);
                    }
                }
                true
            }
            Message::Binary(data) => {
                warn!("Received unexpected binary message ({} bytes)", data.len());
                true
            }
            Message::Ping(data) => {
                if let Err(e) = self.session.pong(&data).await {
                    error!("Failed to send pong: {}", e);
                    return false;
                }
                true
            }
            Message::Pong(_) => {
                // Update heartbeat timestamp if we have an agent_id
                if let Some(ref id) = self.agent_id {
                    self.state.update_heartbeat(id).await;
                }
                true
            }
            Message::Close(reason) => {
                info!("Agent initiated close: {:?}", reason);
                false
            }
            Message::Continuation(_) => {
                warn!("Received unexpected continuation frame");
                true
            }
            Message::Nop => true,
        }
    }

    /// Process a parsed agent message.
    async fn process_agent_message(&mut self, msg: AgentMessage) {
        match msg {
            AgentMessage::RegistrationRequest {
                hostname,
                ip_address,
                volume_base,
                totp,
            } => {
                self.handle_registration(hostname, ip_address, volume_base, totp)
                    .await;
            }
            AgentMessage::Heartbeat { containers } => {
                if let Some(ref id) = self.agent_id {
                    debug!(
                        "Heartbeat from {}: {} containers",
                        id,
                        containers.len()
                    );
                    self.state.update_heartbeat(id).await;
                } else {
                    warn!("Received heartbeat from unregistered agent");
                }
            }
            AgentMessage::DeployResult {
                app_id,
                success,
                error,
            } => {
                if let Some(ref id) = self.agent_id {
                    if success {
                        info!("Agent {} deployed {} successfully", id, app_id);
                    } else {
                        error!(
                            "Agent {} failed to deploy {}: {:?}",
                            id, app_id, error
                        );
                    }
                }
            }
            AgentMessage::LogStream { container_id, line } => {
                debug!("Log from {}: {}", container_id, line);
                // TODO: Forward logs to interested clients
            }
        }
    }

    /// Handle an agent registration request.
    async fn handle_registration(
        &mut self,
        hostname: String,
        ip_address: std::net::IpAddr,
        volume_base: String,
        totp: Option<String>,
    ) {
        info!(
            "Registration request from {} ({})",
            hostname, ip_address
        );

        // For now, implement auto-approval policy
        // In production, this would check against configured policies
        let (status, response) = self.evaluate_registration(&hostname, &totp).await;

        match status {
            AgentStatus::Approved => {
                // Create agent in database first
                let create_agent = CreateAgent {
                    hostname: hostname.clone(),
                    ip_address,
                    volume_base: volume_base.clone(),
                    certificate_fingerprint: None,
                };

                // Save to database
                let agent_row = match self.state.agent_repo.create(&create_agent).await {
                    Ok(row) => row,
                    Err(e) => {
                        error!("Failed to save agent to database: {}", e);
                        let _ = self
                            .send_to_agent(ServerMessage::RegistrationRejected {
                                reason: "Internal server error".to_string(),
                            })
                            .await;
                        return;
                    }
                };

                // Update status to approved
                if let Err(e) = self
                    .state
                    .agent_repo
                    .update_status(agent_row.id, AgentStatus::Approved)
                    .await
                {
                    error!("Failed to approve agent: {}", e);
                }

                // Create agent ID from database row
                let agent_id = AgentId(agent_row.id.to_string());

                // Create in-memory agent record
                let agent = Agent {
                    id: agent_id.clone(),
                    hostname,
                    ip_address,
                    status: AgentStatus::Approved,
                    volume_base,
                    last_seen: Some(chrono::Utc::now()),
                    certificate_fingerprint: None,
                };

                // Register in memory
                self.state
                    .register_agent(agent, self.server_tx.clone())
                    .await;

                // Store agent ID in session
                self.agent_id = Some(agent_id.clone());

                info!("Agent {} registered and approved", agent_id);

                // Send approval response
                let _ = self
                    .send_to_agent(ServerMessage::RegistrationApproved {
                        agent_id,
                        certificate: String::new(), // TODO: Generate mTLS cert
                    })
                    .await;
            }
            AgentStatus::Pending => {
                info!("Agent registration pending manual approval");
                let _ = self.send_to_agent(ServerMessage::RegistrationPending).await;
            }
            AgentStatus::Rejected => {
                let reason = match response {
                    Some(r) => r,
                    None => "Registration rejected".to_string(),
                };
                warn!("Agent registration rejected: {}", reason);
                let _ = self
                    .send_to_agent(ServerMessage::RegistrationRejected { reason })
                    .await;
            }
            AgentStatus::Disconnected => {
                // This shouldn't happen during registration
                unreachable!()
            }
        }
    }

    /// Evaluate registration request against approval policies.
    ///
    /// Returns the resulting status and optional reason message.
    async fn evaluate_registration(
        &self,
        _hostname: &str,
        _totp: &Option<String>,
    ) -> (AgentStatus, Option<String>) {
        // TODO: Implement configurable approval policies:
        // - Auto-approve all
        // - Require TOTP
        // - Require manual approval
        // - IP/hostname whitelist

        // For now, auto-approve all registrations
        (AgentStatus::Approved, None)
    }

    /// Send a message to the connected agent.
    ///
    /// Returns `false` if the send failed and the session should be terminated.
    async fn send_to_agent(&mut self, msg: ServerMessage) -> bool {
        match serde_json::to_string(&msg) {
            Ok(json) => {
                if let Err(e) = self.session.text(json).await {
                    error!("Failed to send message to agent: {}", e);
                    return false;
                }
                true
            }
            Err(e) => {
                error!("Failed to serialize message: {}", e);
                true
            }
        }
    }

    /// Handle agent disconnect.
    async fn handle_disconnect(&mut self) {
        if let Some(ref agent_id) = self.agent_id {
            info!("Agent {} disconnected", agent_id);

            // Update status in database
            if let Ok(uuid) = Uuid::parse_str(&agent_id.0) {
                if let Err(e) = self
                    .state
                    .agent_repo
                    .update_status(uuid, AgentStatus::Disconnected)
                    .await
                {
                    error!("Failed to update agent status: {}", e);
                }
            }

            // Remove from connected agents
            self.state.unregister_agent(agent_id).await;
        } else {
            debug!("Unregistered agent disconnected");
        }

        // Attempt graceful close (clone session since close consumes it)
        let _ = self.session.clone().close(Some(CloseReason {
            code: CloseCode::Normal,
            description: Some("Session ended".into()),
        })).await;
    }
}
