//! Docker integration module for ROCI.
//!
//! This module provides a high-level interface to Docker operations
//! using the bollard crate.

mod client;
mod compose;
mod containers;

pub use client::{DockerClient, DockerVersion};
pub use compose::ComposeResult;

#[cfg(test)]
mod integration_tests {
    use super::*;

    /// Integration test that requires Docker to be available.
    /// Run with: cargo test -- --ignored
    #[tokio::test]
    #[ignore = "Requires Docker to be available"]
    async fn test_docker_connection() {
        let client = DockerClient::connect().await;
        assert!(client.is_ok(), "Failed to connect to Docker: {:?}", client);

        let client = client.unwrap();

        // Test ping
        let ping = client.ping().await;
        assert!(ping.is_ok(), "Docker ping failed: {:?}", ping);

        // Test version
        let version = client.version().await;
        assert!(version.is_ok(), "Failed to get Docker version: {:?}", version);

        let version = version.unwrap();
        assert!(!version.version.is_empty());
        assert!(!version.api_version.is_empty());

        println!("Docker version: {}", version.version);
        println!("API version: {}", version.api_version);
    }

    /// Integration test for listing containers.
    /// Run with: cargo test -- --ignored
    #[tokio::test]
    #[ignore = "Requires Docker to be available"]
    async fn test_list_containers() {
        let client = DockerClient::connect().await.expect("Failed to connect to Docker");

        let containers = client.list_containers().await;
        assert!(
            containers.is_ok(),
            "Failed to list containers: {:?}",
            containers
        );

        let containers = containers.unwrap();
        println!("Found {} containers", containers.len());

        for container in &containers {
            println!(
                "  - {} ({}) - {:?} - compose: {:?}",
                container.name, container.image, container.state, container.compose_project
            );
        }

        // Group by compose project
        let groups = DockerClient::group_by_compose_project(&containers);
        println!("Grouped into {} projects", groups.len());

        for (project, containers) in &groups {
            match project {
                Some(name) => println!("  Project '{}': {} containers", name, containers.len()),
                None => println!("  Standalone: {} containers", containers.len()),
            }
        }
    }

    /// Integration test for compose availability.
    #[tokio::test]
    #[ignore = "Requires Docker to be available"]
    async fn test_compose_available() {
        let available = DockerClient::compose_available().await;
        println!("Docker Compose available: {}", available);
        // Don't assert - compose might not be installed
    }
}
