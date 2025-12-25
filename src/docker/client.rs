//! Docker client wrapper for ROCI.
//!
//! Provides a high-level interface to the Docker API using bollard.

use bollard::Docker;

use crate::error::RociError;

/// Docker version information
#[derive(Debug, Clone)]
pub struct DockerVersion {
    /// Docker version string
    pub version: String,
    /// Docker API version
    pub api_version: String,
}

/// Wrapper around the bollard Docker client.
///
/// Provides a simplified interface for ROCI's Docker operations.
#[derive(Clone)]
pub struct DockerClient {
    pub(crate) inner: Docker,
}

impl DockerClient {
    /// Connect to Docker via the Unix socket.
    ///
    /// Attempts to connect to `/var/run/docker.sock` by default.
    ///
    /// # Errors
    ///
    /// Returns an error if the Docker socket is not available or
    /// the connection fails.
    pub async fn connect() -> Result<Self, RociError> {
        let docker = Docker::connect_with_socket_defaults()
            .map_err(|e| RociError::Docker(format!("Failed to connect to Docker: {}", e)))?;

        let client = Self { inner: docker };

        // Verify connection by pinging
        client.ping().await?;

        Ok(client)
    }

    /// Connect to Docker with a custom socket path.
    ///
    /// # Errors
    ///
    /// Returns an error if the connection fails.
    pub async fn connect_with_socket(socket_path: &str) -> Result<Self, RociError> {
        let docker = Docker::connect_with_socket(socket_path, 120, bollard::API_DEFAULT_VERSION)
            .map_err(|e| {
                RociError::Docker(format!(
                    "Failed to connect to Docker at {}: {}",
                    socket_path, e
                ))
            })?;

        let client = Self { inner: docker };
        client.ping().await?;

        Ok(client)
    }

    /// Check if Docker is available and responsive.
    ///
    /// # Errors
    ///
    /// Returns an error if Docker does not respond to the ping.
    pub async fn ping(&self) -> Result<(), RociError> {
        self.inner
            .ping()
            .await
            .map_err(|e| RociError::Docker(format!("Docker ping failed: {}", e)))?;
        Ok(())
    }

    /// Get access to the inner bollard Docker client.
    ///
    /// This is useful for operations not wrapped by DockerClient.
    pub fn inner(&self) -> &Docker {
        &self.inner
    }

    /// Get Docker version information.
    ///
    /// # Errors
    ///
    /// Returns an error if the version info cannot be retrieved.
    pub async fn version(&self) -> Result<DockerVersion, RociError> {
        let version = self
            .inner
            .version()
            .await
            .map_err(|e| RociError::Docker(format!("Failed to get Docker version: {}", e)))?;

        Ok(DockerVersion {
            version: version.version.unwrap_or_else(|| "unknown".to_string()),
            api_version: version.api_version.unwrap_or_else(|| "unknown".to_string()),
        })
    }
}

impl std::fmt::Debug for DockerClient {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DockerClient")
            .field("inner", &"Docker { ... }")
            .finish()
    }
}
