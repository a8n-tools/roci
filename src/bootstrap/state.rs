//! Wizard state management for the bootstrap process.

use std::sync::Arc;
use tokio::sync::RwLock;

/// State maintained throughout the bootstrap wizard.
#[derive(Debug, Default)]
pub struct WizardState {
    /// Domain or IP address for the ROCI server
    pub domain: Option<String>,

    /// Admin username
    pub admin_username: Option<String>,

    /// Admin password (stored temporarily during setup)
    pub admin_password: Option<String>,

    /// TOTP secret for 2FA
    pub totp_secret: Option<String>,

    /// Whether TOTP has been confirmed
    pub totp_confirmed: bool,

    /// Infisical client ID (generated during deploy)
    pub infisical_client_id: Option<String>,

    /// Infisical client secret (generated during deploy)
    pub infisical_client_secret: Option<String>,

    /// Whether deployment has completed
    pub deployed: bool,
}

impl WizardState {
    /// Create a new empty wizard state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Check if step 1 (domain) is complete.
    pub fn step1_complete(&self) -> bool {
        self.domain.is_some()
    }

    /// Check if step 2 (admin) is complete.
    pub fn step2_complete(&self) -> bool {
        self.admin_username.is_some() && self.admin_password.is_some()
    }

    /// Check if step 3 (TOTP) is complete.
    pub fn step3_complete(&self) -> bool {
        self.totp_confirmed
    }

    /// Check if step 4 (deploy) is complete.
    pub fn step4_complete(&self) -> bool {
        self.deployed
    }

    /// Reset the state for a fresh start.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}

/// Thread-safe wrapper around WizardState.
pub type SharedWizardState = Arc<RwLock<WizardState>>;

/// Create a new shared wizard state.
pub fn new_shared_state() -> SharedWizardState {
    Arc::new(RwLock::new(WizardState::new()))
}
