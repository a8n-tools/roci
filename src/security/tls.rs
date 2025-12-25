//! TLS/mTLS certificate handling for ROCI.
//!
//! Provides functionality for generating keypairs, CSRs, and managing
//! agent certificates for mTLS authentication.

use std::fs;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rcgen::{CertificateParams, DnType, KeyPair};
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use sha2::{Digest, Sha256};
use tracing::{debug, info};

use crate::error::RociError;

/// Algorithm to use for key generation (ECDSA P-256)
const KEY_ALGORITHM: &rcgen::SignatureAlgorithm = &rcgen::PKCS_ECDSA_P256_SHA256;

/// Agent certificate and private key.
#[derive(Debug, Clone)]
pub struct AgentCertificate {
    /// Private key in PEM format.
    pub private_key_pem: String,
    /// Certificate chain in PEM format.
    pub certificate_pem: String,
    /// SHA-256 fingerprint of the certificate (hex encoded).
    pub fingerprint: String,
}

/// Result of CSR generation.
#[derive(Debug)]
pub struct CsrResult {
    /// The generated key pair.
    pub key_pair: KeyPair,
    /// Private key in PEM format.
    pub private_key_pem: String,
    /// CSR in PEM format.
    pub csr_pem: String,
}

/// Generate a new keypair and CSR for agent registration.
///
/// The CSR will include the hostname as a Subject Alternative Name (SAN).
pub fn generate_csr(hostname: &str) -> Result<CsrResult, RociError> {
    info!("Generating keypair and CSR for hostname: {}", hostname);

    // Generate a new ECDSA P-256 key pair
    let key_pair = KeyPair::generate_for(KEY_ALGORITHM)
        .map_err(|e| RociError::Certificate(format!("Failed to generate keypair: {}", e)))?;

    let private_key_pem = key_pair.serialize_pem();

    // Create certificate parameters for the CSR
    let mut params = CertificateParams::default();

    // Set subject distinguished name
    params
        .distinguished_name
        .push(DnType::CommonName, hostname);
    params
        .distinguished_name
        .push(DnType::OrganizationName, "ROCI Agent");

    // Add Subject Alternative Names
    params.subject_alt_names = vec![
        rcgen::SanType::DnsName(hostname.try_into().map_err(|e| {
            RociError::Certificate(format!("Invalid hostname for SAN: {}", e))
        })?),
    ];

    // Generate a self-signed certificate (we'll use the params to show intent for CSR)
    // In practice, we send the public key info to the server which generates the actual cert
    let cert = params
        .self_signed(&key_pair)
        .map_err(|e| RociError::Certificate(format!("Failed to generate certificate: {}", e)))?;

    // We'll use the certificate as a placeholder CSR
    // The server will use the hostname and generate a proper cert
    let csr_pem = cert.pem();

    debug!("Generated CSR with {} bytes", csr_pem.len());

    Ok(CsrResult {
        key_pair,
        private_key_pem,
        csr_pem,
    })
}

/// Calculate the SHA-256 fingerprint of a certificate.
///
/// Returns the fingerprint as a colon-separated hex string (e.g., "AB:CD:EF:...").
pub fn fingerprint(cert_pem: &str) -> Result<String, RociError> {
    // Parse the PEM certificate
    let cert_der = parse_certificate_pem(cert_pem)?;

    // Calculate SHA-256 hash of DER-encoded certificate
    let mut hasher = Sha256::new();
    hasher.update(cert_der.as_ref());
    let hash = hasher.finalize();

    // Convert to colon-separated hex string
    let fingerprint = hash
        .iter()
        .map(|b| format!("{:02X}", b))
        .collect::<Vec<_>>()
        .join(":");

    Ok(fingerprint)
}

/// Calculate the SHA-256 fingerprint of a certificate (compact hex, no colons).
pub fn fingerprint_compact(cert_pem: &str) -> Result<String, RociError> {
    let cert_der = parse_certificate_pem(cert_pem)?;

    let mut hasher = Sha256::new();
    hasher.update(cert_der.as_ref());
    let hash = hasher.finalize();

    Ok(hex::encode(hash))
}

/// Parse a PEM-encoded certificate and return the DER bytes.
fn parse_certificate_pem(cert_pem: &str) -> Result<CertificateDer<'static>, RociError> {
    let mut reader = BufReader::new(cert_pem.as_bytes());

    let certs = rustls_pemfile::certs(&mut reader)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| RociError::Certificate(format!("Failed to parse certificate PEM: {}", e)))?;

    certs
        .into_iter()
        .next()
        .ok_or_else(|| RociError::Certificate("No certificate found in PEM".to_string()))
}

/// Parse a PEM-encoded private key.
fn parse_private_key_pem(key_pem: &str) -> Result<PrivateKeyDer<'static>, RociError> {
    let mut reader = BufReader::new(key_pem.as_bytes());

    // Try to read any type of private key
    let keys = rustls_pemfile::private_key(&mut reader)
        .map_err(|e| RociError::Certificate(format!("Failed to parse private key PEM: {}", e)))?;

    keys.ok_or_else(|| RociError::Certificate("No private key found in PEM".to_string()))
}

/// Load certificate and key for mTLS connection.
///
/// Returns a rustls ClientConfig configured for mTLS client authentication.
pub fn load_client_config(
    cert_pem: &str,
    key_pem: &str,
    ca_cert_pem: Option<&str>,
) -> Result<rustls::ClientConfig, RociError> {
    // Parse client certificate
    let mut cert_reader = BufReader::new(cert_pem.as_bytes());
    let certs: Vec<CertificateDer<'static>> = rustls_pemfile::certs(&mut cert_reader)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| RociError::Certificate(format!("Failed to parse client cert: {}", e)))?;

    if certs.is_empty() {
        return Err(RociError::Certificate(
            "No certificates found in PEM".to_string(),
        ));
    }

    // Parse private key
    let key = parse_private_key_pem(key_pem)?;

    // Build root certificate store
    let mut root_store = rustls::RootCertStore::empty();

    // If a CA certificate is provided, add it to the root store
    if let Some(ca_pem) = ca_cert_pem {
        let mut ca_reader = BufReader::new(ca_pem.as_bytes());
        let ca_certs: Vec<CertificateDer<'static>> = rustls_pemfile::certs(&mut ca_reader)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| RociError::Certificate(format!("Failed to parse CA cert: {}", e)))?;

        for ca_cert in ca_certs {
            root_store.add(ca_cert).map_err(|e| {
                RociError::Certificate(format!("Failed to add CA cert to root store: {}", e))
            })?;
        }
    } else {
        // Use webpki roots as fallback (for public CAs)
        root_store.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    }

    // Build client config with client authentication
    let config = rustls::ClientConfig::builder()
        .with_root_certificates(root_store)
        .with_client_auth_cert(certs, key)
        .map_err(|e| RociError::Certificate(format!("Failed to build client config: {}", e)))?;

    Ok(config)
}

/// Load server TLS config for mTLS (requires client certificates).
pub fn load_server_config(
    cert_pem: &str,
    key_pem: &str,
    ca_cert_pem: &str,
) -> Result<rustls::ServerConfig, RociError> {
    // Parse server certificate
    let mut cert_reader = BufReader::new(cert_pem.as_bytes());
    let certs: Vec<CertificateDer<'static>> = rustls_pemfile::certs(&mut cert_reader)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| RociError::Certificate(format!("Failed to parse server cert: {}", e)))?;

    if certs.is_empty() {
        return Err(RociError::Certificate(
            "No certificates found in PEM".to_string(),
        ));
    }

    // Parse private key
    let key = parse_private_key_pem(key_pem)?;

    // Build client certificate verifier using the CA cert
    let mut ca_reader = BufReader::new(ca_cert_pem.as_bytes());
    let ca_certs: Vec<CertificateDer<'static>> = rustls_pemfile::certs(&mut ca_reader)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| RociError::Certificate(format!("Failed to parse CA cert: {}", e)))?;

    let mut root_store = rustls::RootCertStore::empty();
    for ca_cert in ca_certs {
        root_store.add(ca_cert).map_err(|e| {
            RociError::Certificate(format!("Failed to add CA cert: {}", e))
        })?;
    }

    // Create client certificate verifier that requires valid client certs
    let client_cert_verifier = rustls::server::WebPkiClientVerifier::builder(Arc::new(root_store))
        .build()
        .map_err(|e| RociError::Certificate(format!("Failed to build client verifier: {}", e)))?;

    // Build server config
    let config = rustls::ServerConfig::builder()
        .with_client_cert_verifier(client_cert_verifier)
        .with_single_cert(certs, key)
        .map_err(|e| RociError::Certificate(format!("Failed to build server config: {}", e)))?;

    Ok(config)
}

/// Credential storage paths.
#[derive(Debug, Clone)]
pub struct CredentialPaths {
    /// Base directory for credentials.
    pub base_dir: PathBuf,
    /// Path to the private key file.
    pub key_path: PathBuf,
    /// Path to the certificate file.
    pub cert_path: PathBuf,
    /// Path to the CA certificate file.
    pub ca_cert_path: PathBuf,
}

impl CredentialPaths {
    /// Create credential paths for the agent.
    pub fn for_agent() -> Self {
        // Use /etc/roci for system-wide or ~/.roci for user
        let base_dir = if std::env::var("ROCI_CONFIG_DIR").is_ok() {
            PathBuf::from(std::env::var("ROCI_CONFIG_DIR").unwrap())
        } else if cfg!(unix) && nix_root_check() {
            PathBuf::from("/etc/roci")
        } else {
            dirs::home_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join(".roci")
        };

        Self {
            key_path: base_dir.join("agent.key"),
            cert_path: base_dir.join("agent.crt"),
            ca_cert_path: base_dir.join("ca.crt"),
            base_dir,
        }
    }

    /// Create credential paths for the server CA.
    pub fn for_server_ca() -> Self {
        let base_dir = if let Ok(dir) = std::env::var("ROCI_CONFIG_DIR") {
            PathBuf::from(dir)
        } else if cfg!(unix) && nix_root_check() {
            PathBuf::from("/etc/roci")
        } else {
            dirs::home_dir()
                .unwrap_or_else(|| PathBuf::from("."))
                .join(".roci")
        };

        Self {
            key_path: base_dir.join("ca.key"),
            cert_path: base_dir.join("ca.crt"),
            ca_cert_path: base_dir.join("ca.crt"), // Same file for CA
            base_dir,
        }
    }

    /// Check if credentials exist.
    pub fn exists(&self) -> bool {
        self.key_path.exists() && self.cert_path.exists()
    }
}

/// Check if running as root (Unix only).
fn nix_root_check() -> bool {
    #[cfg(unix)]
    {
        unsafe { libc::geteuid() == 0 }
    }
    #[cfg(not(unix))]
    {
        false
    }
}

/// Credential manager for storing and loading agent credentials.
pub struct CredentialManager {
    paths: CredentialPaths,
}

impl CredentialManager {
    /// Create a new credential manager.
    pub fn new(paths: CredentialPaths) -> Self {
        Self { paths }
    }

    /// Create a credential manager for the agent.
    pub fn for_agent() -> Self {
        Self::new(CredentialPaths::for_agent())
    }

    /// Get the credential paths.
    pub fn paths(&self) -> &CredentialPaths {
        &self.paths
    }

    /// Check if credentials exist.
    pub fn credentials_exist(&self) -> bool {
        self.paths.exists()
    }

    /// Save credentials securely.
    ///
    /// Sets appropriate file permissions (600 for key, 644 for cert on Unix).
    pub fn save_credentials(&self, key_pem: &str, cert_pem: &str) -> Result<(), RociError> {
        info!("Saving credentials to {:?}", self.paths.base_dir);

        // Create directory if it doesn't exist
        fs::create_dir_all(&self.paths.base_dir).map_err(|e| {
            RociError::Certificate(format!(
                "Failed to create credential directory {:?}: {}",
                self.paths.base_dir, e
            ))
        })?;

        // Write private key with restrictive permissions
        self.write_file_with_permissions(&self.paths.key_path, key_pem, 0o600)?;

        // Write certificate
        self.write_file_with_permissions(&self.paths.cert_path, cert_pem, 0o644)?;

        info!(
            "Credentials saved: key={:?}, cert={:?}",
            self.paths.key_path, self.paths.cert_path
        );

        Ok(())
    }

    /// Save the CA certificate.
    pub fn save_ca_cert(&self, ca_cert_pem: &str) -> Result<(), RociError> {
        fs::create_dir_all(&self.paths.base_dir).map_err(|e| {
            RociError::Certificate(format!(
                "Failed to create credential directory: {}",
                e
            ))
        })?;

        self.write_file_with_permissions(&self.paths.ca_cert_path, ca_cert_pem, 0o644)?;

        info!("CA certificate saved: {:?}", self.paths.ca_cert_path);

        Ok(())
    }

    /// Load credentials from disk.
    pub fn load_credentials(&self) -> Result<AgentCertificate, RociError> {
        info!("Loading credentials from {:?}", self.paths.base_dir);

        let private_key_pem = fs::read_to_string(&self.paths.key_path).map_err(|e| {
            RociError::Certificate(format!(
                "Failed to read private key {:?}: {}",
                self.paths.key_path, e
            ))
        })?;

        let certificate_pem = fs::read_to_string(&self.paths.cert_path).map_err(|e| {
            RociError::Certificate(format!(
                "Failed to read certificate {:?}: {}",
                self.paths.cert_path, e
            ))
        })?;

        let cert_fingerprint = fingerprint(&certificate_pem)?;

        Ok(AgentCertificate {
            private_key_pem,
            certificate_pem,
            fingerprint: cert_fingerprint,
        })
    }

    /// Load CA certificate from disk.
    pub fn load_ca_cert(&self) -> Result<String, RociError> {
        fs::read_to_string(&self.paths.ca_cert_path).map_err(|e| {
            RociError::Certificate(format!(
                "Failed to read CA certificate {:?}: {}",
                self.paths.ca_cert_path, e
            ))
        })
    }

    /// Write a file with specific permissions (Unix only, ignored on other platforms).
    fn write_file_with_permissions(
        &self,
        path: &Path,
        content: &str,
        #[allow(unused_variables)] mode: u32,
    ) -> Result<(), RociError> {
        fs::write(path, content).map_err(|e| {
            RociError::Certificate(format!("Failed to write {:?}: {}", path, e))
        })?;

        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let permissions = fs::Permissions::from_mode(mode);
            fs::set_permissions(path, permissions).map_err(|e| {
                RociError::Certificate(format!(
                    "Failed to set permissions on {:?}: {}",
                    path, e
                ))
            })?;
        }

        Ok(())
    }
}

/// Simple hex encoding (to avoid adding another dependency).
mod hex {
    pub fn encode(bytes: impl AsRef<[u8]>) -> String {
        bytes
            .as_ref()
            .iter()
            .map(|b| format!("{:02x}", b))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_csr() {
        let result = generate_csr("test-agent.local");
        assert!(result.is_ok(), "CSR generation failed: {:?}", result);

        let csr_result = result.unwrap();
        // We generate a self-signed cert as a placeholder (contains public key info)
        assert!(csr_result.csr_pem.contains("-----BEGIN CERTIFICATE-----"));
        assert!(csr_result.private_key_pem.contains("-----BEGIN PRIVATE KEY-----"));
    }

    #[test]
    fn test_fingerprint() {
        // A minimal self-signed test certificate
        let cert_pem = r#"-----BEGIN CERTIFICATE-----
MIIBkTCB+wIJAKHBfpHYLOsAMAoGCCqGSM49BAMCMBQxEjAQBgNVBAMMCXRlc3Qt
Y2VydDAeFw0yNDAxMDEwMDAwMDBaFw0yNTAxMDEwMDAwMDBaMBQxEjAQBgNVBAMM
CXRlc3QtY2VydDBZMBMGByqGSM49AgEGCCqGSM49AwEHA0IABKvPmxuJO8XK2CfN
sXmQqGOHGd0G6qKhO7dY2V0fFJ5c3IXL7nZl5W5f3VhJIu5Y6R6c0n1E5vQ7fF3B
Fq9kX6MwMC4wLAYDVR0RBCUwI4IJdGVzdC1jZXJ0hwR/AAABhxAAAAAAAAAAAAAA
AAAAAAABMAoGCCqGSM49BAMCA0gAMEUCIQDYGpfJEy7xJz4aKrN3LvZe9jFV7JYY
bF7nXvQ9lLtlXwIgKpQmUgN2N5ZCZ9M9sZN8f7lB5y6vQOhKdF8X0n8hVrs=
-----END CERTIFICATE-----"#;

        let result = fingerprint(cert_pem);
        assert!(result.is_ok(), "Fingerprint calculation failed: {:?}", result);

        let fp = result.unwrap();
        // Fingerprint should be 64 hex chars + 31 colons = 95 chars
        assert!(fp.contains(":"), "Fingerprint should contain colons");
        assert_eq!(fp.split(':').count(), 32, "SHA-256 should have 32 bytes");
    }

    #[test]
    fn test_credential_paths() {
        let paths = CredentialPaths::for_agent();
        assert!(paths.key_path.to_string_lossy().contains("agent.key"));
        assert!(paths.cert_path.to_string_lossy().contains("agent.crt"));
    }
}
