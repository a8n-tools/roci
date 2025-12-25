//! WebSocket upgrade handler for agent connections.

use actix_web::{rt, web, HttpRequest, HttpResponse};
use tokio::sync::mpsc;
use tracing::info;

use crate::server::state::AppState;

use super::session::AgentSession;

/// Handle WebSocket upgrade request from an agent.
///
/// This endpoint accepts WebSocket connections at `/ws/agent` and
/// spawns a new session handler for each connected agent.
pub async fn agent_ws(
    req: HttpRequest,
    stream: web::Payload,
    state: web::Data<AppState>,
) -> Result<HttpResponse, actix_web::Error> {
    info!(
        "WebSocket connection request from {:?}",
        req.connection_info().peer_addr()
    );

    // Upgrade the HTTP connection to WebSocket
    let (response, session, msg_stream) = actix_ws::handle(&req, stream)?;

    // Create channel for server -> agent messages
    let (tx, rx) = mpsc::channel(32);

    // Create the agent session
    let agent_session = AgentSession::new(session, msg_stream, rx, tx, state);

    // Spawn the session handler as a local task (actix-ws types are not Send)
    rt::spawn(agent_session.run());

    Ok(response)
}
