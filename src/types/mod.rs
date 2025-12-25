//! Core domain types for ROCI.
//!
//! This module contains all the shared types used across the bootstrap,
//! server, and agent modes.

pub mod agent;
pub mod application;
pub mod container;
pub mod message;
pub mod policy;

// Re-export commonly used types
pub use agent::{Agent, AgentId, AgentStatus};
pub use application::{Application, ApplicationUri, ManagementState};
pub use container::{Container, ContainerId, ContainerState};
pub use message::{AgentMessage, SecretRef, ServerMessage};
pub use policy::{ApprovalPolicy, PolicyAction, PolicyMatchType};

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn test_agent_message_heartbeat_roundtrip() {
        let container = Container {
            id: ContainerId("abc123".to_string()),
            name: "nginx".to_string(),
            image: "nginx:latest".to_string(),
            state: ContainerState::Running,
            compose_project: Some("myapp".to_string()),
            labels: HashMap::from([("env".to_string(), "prod".to_string())]),
        };

        let message = AgentMessage::Heartbeat {
            containers: vec![container],
        };

        // Serialize to JSON
        let json = serde_json::to_string(&message).expect("Failed to serialize");

        // Verify the JSON structure
        assert!(json.contains(r#""type":"heartbeat""#));
        assert!(json.contains(r#""name":"nginx""#));

        // Deserialize back
        let parsed: AgentMessage = serde_json::from_str(&json).expect("Failed to deserialize");

        // Verify the round-trip
        match parsed {
            AgentMessage::Heartbeat { containers } => {
                assert_eq!(containers.len(), 1);
                assert_eq!(containers[0].name, "nginx");
                assert_eq!(containers[0].id.0, "abc123");
                match &containers[0].state {
                    ContainerState::Running => {}
                    _ => panic!("Expected Running state"),
                }
            }
            _ => panic!("Expected Heartbeat message"),
        }
    }

    #[test]
    fn test_server_message_deploy_roundtrip() {
        let message = ServerMessage::Deploy {
            app_id: "https://blog.example.com".to_string(),
            compose_yml: "version: '3'\nservices:\n  web:\n    image: nginx".to_string(),
            secrets: vec![SecretRef {
                name: "DB_PASSWORD".to_string(),
                value: "secret123".to_string(),
            }],
        };

        let json = serde_json::to_string(&message).expect("Failed to serialize");
        assert!(json.contains(r#""type":"deploy""#));

        let parsed: ServerMessage = serde_json::from_str(&json).expect("Failed to deserialize");
        match parsed {
            ServerMessage::Deploy {
                app_id,
                compose_yml,
                secrets,
            } => {
                assert_eq!(app_id, "https://blog.example.com");
                assert!(compose_yml.contains("nginx"));
                assert_eq!(secrets.len(), 1);
                assert_eq!(secrets[0].name, "DB_PASSWORD");
            }
            _ => panic!("Expected Deploy message"),
        }
    }

    #[test]
    fn test_container_state_exited_serialization() {
        let state = ContainerState::Exited { code: 137 };
        let json = serde_json::to_string(&state).expect("Failed to serialize");
        assert!(json.contains(r#""status":"exited""#));
        assert!(json.contains(r#""code":137"#));

        let parsed: ContainerState = serde_json::from_str(&json).expect("Failed to deserialize");
        match parsed {
            ContainerState::Exited { code } => assert_eq!(code, 137),
            _ => panic!("Expected Exited state"),
        }
    }

    #[test]
    fn test_registration_request_with_totp() {
        use std::net::IpAddr;
        use std::str::FromStr;

        let message = AgentMessage::RegistrationRequest {
            hostname: "docker-host-1".to_string(),
            ip_address: IpAddr::from_str("192.168.1.100").unwrap(),
            volume_base: "/opt/roci/data".to_string(),
            totp: Some("123456".to_string()),
        };

        let json = serde_json::to_string(&message).expect("Failed to serialize");
        assert!(json.contains(r#""type":"registration_request""#));
        assert!(json.contains(r#""hostname":"docker-host-1""#));
        assert!(json.contains(r#""totp":"123456""#));

        let parsed: AgentMessage = serde_json::from_str(&json).expect("Failed to deserialize");
        match parsed {
            AgentMessage::RegistrationRequest {
                hostname,
                ip_address,
                volume_base,
                totp,
            } => {
                assert_eq!(hostname, "docker-host-1");
                assert_eq!(ip_address.to_string(), "192.168.1.100");
                assert_eq!(volume_base, "/opt/roci/data");
                assert_eq!(totp, Some("123456".to_string()));
            }
            _ => panic!("Expected RegistrationRequest message"),
        }
    }
}
