//! Security-related modules for ROCI.
//!
//! This module contains security primitives including volume path validation,
//! TLS/mTLS certificate handling, and other security-related functionality.

pub mod tls;
pub mod volume;

pub use tls::{
    fingerprint, generate_csr, load_client_config, load_server_config, AgentCertificate,
    CredentialManager, CredentialPaths, CsrResult,
};
pub use volume::VolumeValidator;
