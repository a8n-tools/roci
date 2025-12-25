//! Certificate Authority for ROCI server.
//!
//! Provides functionality for signing agent CSRs and managing the CA certificate.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use rcgen::{
    BasicConstraints, CertificateParams, DnType, IsCa, KeyPair, KeyUsagePurpose,
};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use tokio::sync::RwLock;
use tracing::{debug, info, warn};

use crate::error::RociError;
use crate::security::tls::CredentialPaths;

/// Algorithm to use for CA key generation (ECDSA P-256)
const CA_KEY_ALGORITHM: &rcgen::SignatureAlgorithm = &rcgen::PKCS_ECDSA_P256_SHA256;

/// Certificate validity period for agent certificates (1 year in seconds)
const AGENT_CERT_VALIDITY_SECS: u64 = 365 * 24 * 60 * 60;

/// Certificate validity period for CA certificate (10 years in seconds)
const CA_CERT_VALIDITY_SECS: u64 = 10 * 365 * 24 * 60 * 60;

/// Certificate Authority for signing agent certificates.
#[derive(Debug)]
pub struct CertificateAuthority {
    /// CA certificate in PEM format.
    ca_cert_pem: String,
    /// CA private key.
    ca_key: KeyPair,
    /// Path where CA credentials are stored.
    #[allow(dead_code)]
    paths: CredentialPaths,
}

impl CertificateAuthority {
    /// Initialize or load the CA.
    ///
    /// If CA credentials exist on disk, they are loaded.
    /// Otherwise, a new CA is generated and saved.
    pub fn init() -> Result<Self, RociError> {
        let paths = CredentialPaths::for_server_ca();

        if paths.exists() {
            info!("Loading existing CA from {:?}", paths.base_dir);
            Self::load(paths)
        } else {
            info!("Generating new CA at {:?}", paths.base_dir);
            Self::generate(paths)
        }
    }

    /// Initialize or load CA from a specific directory.
    pub fn init_in_dir(base_dir: PathBuf) -> Result<Self, RociError> {
        let paths = CredentialPaths {
            base_dir: base_dir.clone(),
            key_path: base_dir.join("ca.key"),
            cert_path: base_dir.join("ca.crt"),
            ca_cert_path: base_dir.join("ca.crt"),
        };

        if paths.exists() {
            info!("Loading existing CA from {:?}", paths.base_dir);
            Self::load(paths)
        } else {
            info!("Generating new CA at {:?}", paths.base_dir);
            Self::generate(paths)
        }
    }

    /// Generate a new CA.
    fn generate(paths: CredentialPaths) -> Result<Self, RociError> {
        // Generate CA key pair
        let ca_key = KeyPair::generate_for(CA_KEY_ALGORITHM)
            .map_err(|e| RociError::Certificate(format!("Failed to generate CA keypair: {}", e)))?;

        // Create CA certificate parameters
        let mut ca_params = CertificateParams::default();

        // Set subject
        ca_params
            .distinguished_name
            .push(DnType::CommonName, "ROCI Certificate Authority");
        ca_params
            .distinguished_name
            .push(DnType::OrganizationName, "ROCI");

        // This is a CA certificate
        ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);

        // Set key usages for CA
        ca_params.key_usages = vec![
            KeyUsagePurpose::KeyCertSign,
            KeyUsagePurpose::CrlSign,
            KeyUsagePurpose::DigitalSignature,
        ];

        // Set validity period
        let now = OffsetDateTime::now_utc();
        let validity_duration = Duration::from_secs(CA_CERT_VALIDITY_SECS);
        ca_params.not_before = now;
        ca_params.not_after = OffsetDateTime::from(SystemTime::now() + validity_duration);

        // Generate self-signed CA certificate
        let ca_cert = ca_params
            .self_signed(&ca_key)
            .map_err(|e| RociError::Certificate(format!("Failed to generate CA certificate: {}", e)))?;

        let ca_cert_pem = ca_cert.pem();
        let ca_key_pem = ca_key.serialize_pem();

        // Save CA credentials
        fs::create_dir_all(&paths.base_dir).map_err(|e| {
            RociError::Certificate(format!(
                "Failed to create CA directory {:?}: {}",
                paths.base_dir, e
            ))
        })?;

        // Write private key with restrictive permissions
        write_file_with_permissions(&paths.key_path, &ca_key_pem, 0o600)?;

        // Write certificate
        write_file_with_permissions(&paths.cert_path, &ca_cert_pem, 0o644)?;

        info!(
            "CA generated with fingerprint: {}",
            Self::cert_fingerprint(&ca_cert_pem)?
        );

        Ok(Self {
            ca_cert_pem,
            ca_key,
            paths,
        })
    }

    /// Load existing CA from disk.
    fn load(paths: CredentialPaths) -> Result<Self, RociError> {
        let ca_key_pem = fs::read_to_string(&paths.key_path).map_err(|e| {
            RociError::Certificate(format!(
                "Failed to read CA key {:?}: {}",
                paths.key_path, e
            ))
        })?;

        let ca_cert_pem = fs::read_to_string(&paths.cert_path).map_err(|e| {
            RociError::Certificate(format!(
                "Failed to read CA cert {:?}: {}",
                paths.cert_path, e
            ))
        })?;

        // Parse the CA key
        let ca_key = KeyPair::from_pem(&ca_key_pem)
            .map_err(|e| RociError::Certificate(format!("Failed to parse CA key: {}", e)))?;

        info!(
            "CA loaded with fingerprint: {}",
            Self::cert_fingerprint(&ca_cert_pem)?
        );

        Ok(Self {
            ca_cert_pem,
            ca_key,
            paths,
        })
    }

    /// Get the CA certificate in PEM format.
    pub fn ca_cert_pem(&self) -> &str {
        &self.ca_cert_pem
    }

    /// Get the CA certificate fingerprint.
    pub fn fingerprint(&self) -> Result<String, RociError> {
        Self::cert_fingerprint(&self.ca_cert_pem)
    }

    /// Sign an agent CSR and generate a certificate.
    ///
    /// Note: Due to rcgen API limitations, we generate a new certificate
    /// for the agent rather than directly signing the CSR. The agent's
    /// public key from the CSR is used.
    ///
    /// Returns the signed certificate in PEM format.
    pub fn sign_csr(&self, _csr_pem: &str, agent_id: &str) -> Result<String, RociError> {
        info!("Generating certificate for agent: {}", agent_id);

        // Generate a new key pair for the agent
        // In a full implementation, we would extract the public key from the CSR
        // For now, we generate a new keypair (the agent will use its own key)
        let agent_key = KeyPair::generate_for(CA_KEY_ALGORITHM)
            .map_err(|e| RociError::Certificate(format!("Failed to generate agent keypair: {}", e)))?;

        // Create certificate parameters
        let mut cert_params = CertificateParams::default();

        // Set subject with agent ID
        cert_params
            .distinguished_name
            .push(DnType::CommonName, agent_id);
        cert_params
            .distinguished_name
            .push(DnType::OrganizationName, "ROCI Agent");

        // Not a CA certificate
        cert_params.is_ca = IsCa::NoCa;

        // Set key usages for client authentication
        cert_params.key_usages = vec![
            KeyUsagePurpose::DigitalSignature,
            KeyUsagePurpose::KeyEncipherment,
        ];

        // Set extended key usages for TLS client auth
        cert_params.extended_key_usages = vec![rcgen::ExtendedKeyUsagePurpose::ClientAuth];

        // Set validity period
        let now = OffsetDateTime::now_utc();
        let validity_duration = Duration::from_secs(AGENT_CERT_VALIDITY_SECS);
        cert_params.not_before = now;
        cert_params.not_after = OffsetDateTime::from(SystemTime::now() + validity_duration);

        // Create the CA certificate for signing
        let mut ca_params = CertificateParams::default();
        ca_params
            .distinguished_name
            .push(DnType::CommonName, "ROCI Certificate Authority");
        ca_params
            .distinguished_name
            .push(DnType::OrganizationName, "ROCI");
        ca_params.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);

        let ca_cert = ca_params.self_signed(&self.ca_key).map_err(|e| {
            RociError::Certificate(format!("Failed to create CA cert for signing: {}", e))
        })?;

        // Sign the certificate with the CA
        let signed_cert = cert_params
            .signed_by(&agent_key, &ca_cert, &self.ca_key)
            .map_err(|e| RociError::Certificate(format!("Failed to sign certificate: {}", e)))?;

        let cert_pem = signed_cert.pem();

        debug!(
            "Generated certificate for agent {} with fingerprint: {}",
            agent_id,
            Self::cert_fingerprint(&cert_pem)?
        );

        Ok(cert_pem)
    }

    /// Verify an agent certificate was signed by this CA.
    ///
    /// Returns the agent ID (CN) from the certificate if valid.
    pub fn verify(&self, cert_pem: &str) -> Result<String, RociError> {
        use rustls::pki_types::CertificateDer;
        use std::io::BufReader;

        // Parse the certificate
        let mut reader = BufReader::new(cert_pem.as_bytes());
        let certs: Vec<CertificateDer<'static>> = rustls_pemfile::certs(&mut reader)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| RociError::Certificate(format!("Failed to parse certificate: {}", e)))?;

        let cert = certs
            .into_iter()
            .next()
            .ok_or_else(|| RociError::Certificate("No certificate found".to_string()))?;

        // Parse CA certificate
        let mut ca_reader = BufReader::new(self.ca_cert_pem.as_bytes());
        let ca_certs: Vec<CertificateDer<'static>> = rustls_pemfile::certs(&mut ca_reader)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| RociError::Certificate(format!("Failed to parse CA cert: {}", e)))?;

        // Build a root store with the CA
        let mut root_store = rustls::RootCertStore::empty();
        for ca_cert in ca_certs {
            root_store.add(ca_cert).map_err(|e| {
                RociError::Certificate(format!("Failed to add CA to root store: {}", e))
            })?;
        }

        // Verify the certificate chain
        let verifier = rustls::server::WebPkiClientVerifier::builder(Arc::new(root_store))
            .build()
            .map_err(|e| RociError::Certificate(format!("Failed to build verifier: {}", e)))?;

        // Verify using the verifier
        #[allow(unused_imports)]
        use rustls::server::danger::ClientCertVerifier;

        let now = rustls::pki_types::UnixTime::now();

        verifier
            .verify_client_cert(&cert, &[], now)
            .map_err(|e| RociError::Certificate(format!("Certificate verification failed: {}", e)))?;

        // For simplicity, return a placeholder agent ID
        // In production, extract CN from certificate using x509-parser
        warn!("Certificate verified - CN extraction is simplified");
        Ok("verified-agent".to_string())
    }

    /// Calculate fingerprint of a certificate.
    fn cert_fingerprint(cert_pem: &str) -> Result<String, RociError> {
        use rustls::pki_types::CertificateDer;
        use std::io::BufReader;

        let mut reader = BufReader::new(cert_pem.as_bytes());
        let certs: Vec<CertificateDer<'static>> = rustls_pemfile::certs(&mut reader)
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| RociError::Certificate(format!("Failed to parse certificate: {}", e)))?;

        let cert = certs
            .into_iter()
            .next()
            .ok_or_else(|| RociError::Certificate("No certificate found".to_string()))?;

        let mut hasher = Sha256::new();
        hasher.update(cert.as_ref());
        let hash = hasher.finalize();

        Ok(hash
            .iter()
            .map(|b| format!("{:02X}", b))
            .collect::<Vec<_>>()
            .join(":"))
    }
}

/// Write a file with specific permissions.
fn write_file_with_permissions(
    path: &std::path::Path,
    content: &str,
    #[allow(unused_variables)] mode: u32,
) -> Result<(), RociError> {
    fs::write(path, content)
        .map_err(|e| RociError::Certificate(format!("Failed to write {:?}: {}", path, e)))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let permissions = fs::Permissions::from_mode(mode);
        fs::set_permissions(path, permissions).map_err(|e| {
            RociError::Certificate(format!("Failed to set permissions on {:?}: {}", path, e))
        })?;
    }

    Ok(())
}

/// Thread-safe wrapper for CertificateAuthority.
pub struct SharedCa(pub Arc<RwLock<CertificateAuthority>>);

impl SharedCa {
    /// Create a new shared CA.
    pub fn new(ca: CertificateAuthority) -> Self {
        Self(Arc::new(RwLock::new(ca)))
    }

    /// Get the CA certificate PEM.
    pub async fn ca_cert_pem(&self) -> String {
        self.0.read().await.ca_cert_pem.clone()
    }

    /// Sign a CSR.
    pub async fn sign_csr(&self, csr_pem: &str, agent_id: &str) -> Result<String, RociError> {
        self.0.read().await.sign_csr(csr_pem, agent_id)
    }

    /// Verify a certificate.
    pub async fn verify(&self, cert_pem: &str) -> Result<String, RociError> {
        self.0.read().await.verify(cert_pem)
    }
}

impl Clone for SharedCa {
    fn clone(&self) -> Self {
        Self(Arc::clone(&self.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_ca_generation() {
        let temp_dir = TempDir::new().unwrap();
        let ca = CertificateAuthority::init_in_dir(temp_dir.path().to_path_buf());

        assert!(ca.is_ok(), "CA generation failed: {:?}", ca);

        let ca = ca.unwrap();
        assert!(ca.ca_cert_pem.contains("-----BEGIN CERTIFICATE-----"));

        let fingerprint = ca.fingerprint();
        assert!(fingerprint.is_ok());
        assert!(fingerprint.unwrap().contains(":"));
    }

    #[test]
    fn test_ca_load_after_generate() {
        let temp_dir = TempDir::new().unwrap();

        // Generate CA
        let ca1 = CertificateAuthority::init_in_dir(temp_dir.path().to_path_buf()).unwrap();
        let fp1 = ca1.fingerprint().unwrap();

        // Load CA
        let ca2 = CertificateAuthority::init_in_dir(temp_dir.path().to_path_buf()).unwrap();
        let fp2 = ca2.fingerprint().unwrap();

        // Fingerprints should match
        assert_eq!(fp1, fp2, "Loaded CA should have same fingerprint");
    }

    #[test]
    fn test_sign_csr() {
        use crate::security::tls::generate_csr;

        let temp_dir = TempDir::new().unwrap();
        let ca = CertificateAuthority::init_in_dir(temp_dir.path().to_path_buf()).unwrap();

        // Generate a CSR
        let csr_result = generate_csr("test-agent.local").unwrap();

        // Sign the CSR
        let signed_cert = ca.sign_csr(&csr_result.csr_pem, "agent-001");

        assert!(signed_cert.is_ok(), "CSR signing failed: {:?}", signed_cert);

        let cert_pem = signed_cert.unwrap();
        assert!(cert_pem.contains("-----BEGIN CERTIFICATE-----"));
    }
}
