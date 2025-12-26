//! Docker integration module for ROCI.
//!
//! This module provides a high-level interface to Docker operations
//! using the bollard crate.

mod client;
mod compose;
mod containers;

pub use client::{DockerClient, DockerVersion};
pub use compose::{ComposeManager, ComposeResult};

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
        assert!(
            version.is_ok(),
            "Failed to get Docker version: {:?}",
            version
        );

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
        let client = DockerClient::connect()
            .await
            .expect("Failed to connect to Docker");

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
        let available = ComposeManager::is_available().await;
        println!("Docker Compose available: {}", available);
        assert!(
            available,
            "Docker Compose should be available for this test"
        );
    }

    /// Integration test for deploying a simple nginx container via compose.
    /// Run with: cargo test -- --ignored test_compose_deploy_nginx
    #[tokio::test]
    #[ignore = "Requires Docker to be available"]
    async fn test_compose_deploy_nginx() {
        let client = DockerClient::connect()
            .await
            .expect("Failed to connect to Docker");
        let manager = ComposeManager::new(client.clone());

        // Use a unique project name to avoid conflicts
        let project_name = format!("roci-test-{}", std::process::id());

        let compose_yml = r#"
services:
  web:
    image: nginx:alpine
    ports:
      - "18080:80"
"#;

        // Deploy the stack
        println!("Deploying nginx stack as project '{}'...", project_name);
        let result = manager.deploy(compose_yml, &project_name).await;
        assert!(result.is_ok(), "Failed to deploy: {:?}", result);

        let result = result.unwrap();
        println!("Deploy stdout: {}", result.stdout);
        println!("Deploy stderr: {}", result.stderr);

        // Verify the container is running
        let containers = client.list_containers().await.unwrap();
        let nginx_container = containers
            .iter()
            .find(|c| c.compose_project.as_deref() == Some(&project_name));
        assert!(
            nginx_container.is_some(),
            "Nginx container not found in project"
        );

        // Get the status
        let ps_result = manager.ps(&project_name).await;
        assert!(ps_result.is_ok(), "Failed to get status: {:?}", ps_result);
        println!("PS result: {}", ps_result.unwrap().stdout);

        // Clean up - remove the stack
        println!("Cleaning up...");
        let down_result = manager.down(&project_name).await;
        assert!(down_result.is_ok(), "Failed to clean up: {:?}", down_result);

        println!("Test completed successfully!");
    }

    /// Integration test for compose lifecycle operations.
    /// Run with: cargo test -- --ignored test_compose_lifecycle
    #[tokio::test]
    #[ignore = "Requires Docker to be available"]
    async fn test_compose_lifecycle() {
        let client = DockerClient::connect()
            .await
            .expect("Failed to connect to Docker");
        let manager = ComposeManager::new(client);

        let project_name = format!("roci-lifecycle-{}", std::process::id());

        let compose_yml = r#"
services:
  app:
    image: alpine:latest
    command: ["sleep", "infinity"]
"#;

        // Deploy
        let deploy = manager.deploy(compose_yml, &project_name).await;
        assert!(deploy.is_ok(), "Deploy failed: {:?}", deploy);

        // Stop
        let stop = manager.stop(&project_name).await;
        assert!(stop.is_ok(), "Stop failed: {:?}", stop);

        // Start
        let start = manager.start(&project_name).await;
        assert!(start.is_ok(), "Start failed: {:?}", start);

        // Restart
        let restart = manager.restart(&project_name).await;
        assert!(restart.is_ok(), "Restart failed: {:?}", restart);

        // Down (cleanup)
        let down = manager.down(&project_name).await;
        assert!(down.is_ok(), "Down failed: {:?}", down);

        println!("Lifecycle test completed!");
    }
}
