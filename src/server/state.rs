//! Shared application state for the ROCI server.

use std::collections::HashMap;
use std::sync::Arc;

use sqlx::PgPool;
use tokio::sync::{mpsc, RwLock};

use crate::db::{AgentRepository, ApplicationRepository, PolicyRepository, SessionRepository};
use crate::docker::DockerClient;
use crate::error::RociError;
use crate::types::{Agent, AgentId, ServerMessage};

use super::embedded_agent::{EmbeddedAgent, EmbeddedAgentConfig};
use super::policies::PolicyEvaluator;

/// A connected agent with its communication channel.
#[derive(Debug)]
pub struct ConnectedAgent {
    /// The agent's information
    pub agent: Agent,
    /// Channel to send messages to this agent
    pub sender: mpsc::Sender<ServerMessage>,
    /// When the agent last sent a heartbeat
    pub last_heartbeat: std::time::Instant,
}

/// Shared application state for the ROCI server.
pub struct AppState {
    /// Docker client for container operations
    pub docker: DockerClient,
    /// Database connection pool
    pub db_pool: PgPool,
    /// Agent repository for database operations
    pub agent_repo: AgentRepository,
    /// Application repository for database operations
    pub app_repo: ApplicationRepository,
    /// Policy repository for database operations
    pub policy_repo: PolicyRepository,
    /// Session repository for database operations
    pub session_repo: SessionRepository,
    /// Policy evaluator for agent registration
    pub policy_evaluator: PolicyEvaluator,
    /// Connected agents indexed by their ID
    pub agents: RwLock<HashMap<AgentId, ConnectedAgent>>,
    /// Embedded agent for localhost container management (optional)
    pub embedded_agent: Option<EmbeddedAgent>,
    /// Server start time
    pub started_at: std::time::Instant,
}

impl AppState {
    /// Create new application state.
    ///
    /// Connects to Docker and database, runs migrations, and initializes all state.
    pub async fn new(database_url: &str) -> Result<Self, RociError> {
        Self::with_embedded_agent(database_url, None).await
    }

    /// Create new application state with an optional embedded agent.
    ///
    /// Connects to Docker and database, runs migrations, and initializes all state.
    /// If `embedded_agent_config` is provided, an embedded agent will be initialized
    /// to handle container operations on localhost.
    pub async fn with_embedded_agent(
        database_url: &str,
        embedded_agent_config: Option<EmbeddedAgentConfig>,
    ) -> Result<Self, RociError> {
        let docker = DockerClient::connect().await?;
        let db_pool = crate::db::connect(database_url).await?;

        // Run migrations on startup
        crate::db::run_migrations(&db_pool).await?;

        let agent_repo = AgentRepository::new(db_pool.clone());
        let app_repo = ApplicationRepository::new(db_pool.clone());
        let policy_repo = PolicyRepository::new(db_pool.clone());
        let session_repo = SessionRepository::new(db_pool.clone());

        // Load policies from database and initialize evaluator
        let policies = policy_repo.list_enabled().await.unwrap_or_default();
        let policy_evaluator = PolicyEvaluator::with_policies(policies, None);

        // Initialize embedded agent if configured
        let embedded_agent = if let Some(config) = embedded_agent_config {
            Some(EmbeddedAgent::new(docker.clone(), config).await?)
        } else {
            None
        };

        Ok(Self {
            docker,
            db_pool,
            agent_repo,
            app_repo,
            policy_repo,
            session_repo,
            policy_evaluator,
            agents: RwLock::new(HashMap::new()),
            embedded_agent,
            started_at: std::time::Instant::now(),
        })
    }

    /// Create application state with a custom Docker client and database pool.
    ///
    /// Useful for testing or custom configurations.
    pub fn with_docker_and_pool(docker: DockerClient, db_pool: PgPool) -> Self {
        let agent_repo = AgentRepository::new(db_pool.clone());
        let app_repo = ApplicationRepository::new(db_pool.clone());
        let policy_repo = PolicyRepository::new(db_pool.clone());
        let session_repo = SessionRepository::new(db_pool.clone());
        let policy_evaluator = PolicyEvaluator::new(None);

        Self {
            docker,
            db_pool,
            agent_repo,
            app_repo,
            policy_repo,
            session_repo,
            policy_evaluator,
            agents: RwLock::new(HashMap::new()),
            embedded_agent: None,
            started_at: std::time::Instant::now(),
        }
    }

    /// Reload policies from the database.
    pub async fn reload_policies(&self) -> Result<(), RociError> {
        let policies = self.policy_repo.list_enabled().await?;
        self.policy_evaluator.set_policies(policies).await;
        Ok(())
    }

    /// Get the number of connected agents.
    pub async fn agent_count(&self) -> usize {
        self.agents.read().await.len()
    }

    /// Get server uptime in seconds.
    pub fn uptime_secs(&self) -> u64 {
        self.started_at.elapsed().as_secs()
    }

    /// Register a new agent connection.
    pub async fn register_agent(&self, agent: Agent, sender: mpsc::Sender<ServerMessage>) {
        let id = agent.id.clone();
        let connected = ConnectedAgent {
            agent,
            sender,
            last_heartbeat: std::time::Instant::now(),
        };
        self.agents.write().await.insert(id, connected);
    }

    /// Remove an agent connection.
    pub async fn unregister_agent(&self, id: &AgentId) {
        self.agents.write().await.remove(id);
    }

    /// Update the heartbeat time for an agent.
    pub async fn update_heartbeat(&self, id: &AgentId) {
        if let Some(agent) = self.agents.write().await.get_mut(id) {
            agent.last_heartbeat = std::time::Instant::now();
        }
    }

    /// Check if an embedded agent is configured.
    pub fn has_embedded_agent(&self) -> bool {
        self.embedded_agent.is_some()
    }

    /// Get a reference to the embedded agent if configured.
    pub fn embedded_agent(&self) -> Option<&EmbeddedAgent> {
        self.embedded_agent.as_ref()
    }

    /// Check if an agent ID refers to the embedded agent.
    pub fn is_embedded_agent(&self, id: &AgentId) -> bool {
        id.0 == "embedded" && self.embedded_agent.is_some()
    }
}

/// Thread-safe wrapper around AppState.
pub type SharedAppState = Arc<AppState>;

/// Create a new shared application state.
pub async fn new_shared_state(database_url: &str) -> Result<SharedAppState, RociError> {
    Ok(Arc::new(AppState::new(database_url).await?))
}

#[cfg(test)]
mod tests {
    #[test]
    fn test_uptime_calculation() {
        // This is a basic test that doesn't require Docker
        // We can't easily test AppState::new() without Docker available
    }
}
