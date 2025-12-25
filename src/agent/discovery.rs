//! Container discovery for the agent.
//!
//! Discovers Docker containers, networks, volumes, and images on the local host.

use std::collections::HashMap;

use crate::docker::DockerClient;
use crate::error::RociError;
use crate::types::Container;

/// Result of a discovery scan.
#[derive(Debug, Clone)]
pub struct DiscoveryResult {
    /// All discovered containers.
    pub containers: Vec<Container>,
    /// All network names.
    pub networks: Vec<String>,
    /// All volume names.
    pub volumes: Vec<String>,
    /// All image names/tags.
    pub images: Vec<String>,
}

impl DiscoveryResult {
    /// Create an empty discovery result.
    pub fn empty() -> Self {
        Self {
            containers: Vec::new(),
            networks: Vec::new(),
            volumes: Vec::new(),
            images: Vec::new(),
        }
    }

    /// Get containers grouped by compose project.
    pub fn containers_by_project(&self) -> HashMap<Option<String>, Vec<&Container>> {
        DockerClient::group_by_compose_project(&self.containers)
    }

    /// Count of managed containers (part of a compose project).
    pub fn managed_count(&self) -> usize {
        self.containers
            .iter()
            .filter(|c| c.compose_project.is_some())
            .count()
    }

    /// Count of unmanaged containers (not part of a compose project).
    pub fn unmanaged_count(&self) -> usize {
        self.containers
            .iter()
            .filter(|c| c.compose_project.is_none())
            .count()
    }
}

/// Container discovery service.
pub struct ContainerDiscovery {
    docker: DockerClient,
}

impl ContainerDiscovery {
    /// Create a new container discovery service.
    pub fn new(docker: DockerClient) -> Self {
        Self { docker }
    }

    /// Discover all Docker resources on the host.
    pub async fn discover_all(&self) -> Result<DiscoveryResult, RociError> {
        let containers = self.discover_containers().await?;
        let networks = self.discover_networks().await?;
        let volumes = self.discover_volumes().await?;
        let images = self.discover_images().await?;

        Ok(DiscoveryResult {
            containers,
            networks,
            volumes,
            images,
        })
    }

    /// Discover all containers.
    pub async fn discover_containers(&self) -> Result<Vec<Container>, RociError> {
        self.docker.list_containers().await
    }

    /// Discover all networks.
    pub async fn discover_networks(&self) -> Result<Vec<String>, RociError> {
        use bollard::network::ListNetworksOptions;

        let options: ListNetworksOptions<String> = Default::default();
        let networks = self
            .docker
            .inner()
            .list_networks(Some(options))
            .await
            .map_err(|e| RociError::Docker(format!("Failed to list networks: {}", e)))?;

        Ok(networks.into_iter().filter_map(|n| n.name).collect())
    }

    /// Discover all volumes.
    pub async fn discover_volumes(&self) -> Result<Vec<String>, RociError> {
        use bollard::volume::ListVolumesOptions;

        let options: ListVolumesOptions<String> = Default::default();
        let response = self
            .docker
            .inner()
            .list_volumes(Some(options))
            .await
            .map_err(|e| RociError::Docker(format!("Failed to list volumes: {}", e)))?;

        Ok(response
            .volumes
            .unwrap_or_default()
            .into_iter()
            .map(|v| v.name)
            .collect())
    }

    /// Discover all images.
    pub async fn discover_images(&self) -> Result<Vec<String>, RociError> {
        use bollard::image::ListImagesOptions;

        let options = ListImagesOptions::<String> {
            all: false,
            ..Default::default()
        };
        let images = self
            .docker
            .inner()
            .list_images(Some(options))
            .await
            .map_err(|e| RociError::Docker(format!("Failed to list images: {}", e)))?;

        Ok(images
            .into_iter()
            .flat_map(|i| i.repo_tags)
            .filter(|tag| tag != "<none>:<none>")
            .collect())
    }

    /// Group containers by their compose project.
    pub fn group_by_project(containers: &[Container]) -> HashMap<Option<String>, Vec<&Container>> {
        DockerClient::group_by_compose_project(containers)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{ContainerId, ContainerState};

    fn make_container(name: &str, project: Option<&str>) -> Container {
        Container {
            id: ContainerId(format!("id-{}", name)),
            name: name.to_string(),
            image: "test:latest".to_string(),
            state: ContainerState::Running,
            compose_project: project.map(String::from),
            labels: std::collections::HashMap::new(),
        }
    }

    #[test]
    fn test_discovery_result_empty() {
        let result = DiscoveryResult::empty();
        assert!(result.containers.is_empty());
        assert!(result.networks.is_empty());
        assert!(result.volumes.is_empty());
        assert!(result.images.is_empty());
    }

    #[test]
    fn test_discovery_result_counts() {
        let result = DiscoveryResult {
            containers: vec![
                make_container("app-1", Some("myapp")),
                make_container("app-2", Some("myapp")),
                make_container("standalone", None),
            ],
            networks: vec!["bridge".to_string()],
            volumes: vec!["data".to_string()],
            images: vec!["nginx:latest".to_string()],
        };

        assert_eq!(result.managed_count(), 2);
        assert_eq!(result.unmanaged_count(), 1);
    }

    #[test]
    fn test_group_by_project() {
        let containers = vec![
            make_container("app-web", Some("myapp")),
            make_container("app-db", Some("myapp")),
            make_container("other-web", Some("other")),
            make_container("standalone", None),
        ];

        let grouped = ContainerDiscovery::group_by_project(&containers);

        assert_eq!(grouped.get(&Some("myapp".to_string())).unwrap().len(), 2);
        assert_eq!(grouped.get(&Some("other".to_string())).unwrap().len(), 1);
        assert_eq!(grouped.get(&None).unwrap().len(), 1);
    }
}
