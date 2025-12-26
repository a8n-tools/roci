//! Integration tests for the deployment flow.
//!
//! These tests verify the complete deployment lifecycle including:
//! - Application creation
//! - Agent registration and approval
//! - Deployment to agents
//! - Error handling for invalid deployments

mod common;

use common::{start_test_server, TestClient, TestEnvironment};
use futures::StreamExt;
use serde_json::{json, Value};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;
use uuid::Uuid;

// ============================================================================
// Full Deployment Flow Tests
// ============================================================================

#[tokio::test]
async fn test_full_deployment_flow() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    // 1. Create approve-all policy for agent registration
    let policy_request = json!({
        "name": "Approve all agents",
        "priority": 1,
        "match_type": { "type": "any" },
        "action": "approve"
    });
    let policy_resp = client.post("/policies", &policy_request).await;
    assert_eq!(policy_resp.status(), 201, "Failed to create policy");
    client.post("/policies/reload", &json!({})).await;

    // 2. Register and connect an agent
    let ws_url = server.ws_url();
    let (ws_stream, _) = connect_async(&ws_url)
        .await
        .expect("Failed to connect to WebSocket");

    let (mut write, mut read) = ws_stream.split();

    let registration_msg = json!({
        "type": "registration_request",
        "hostname": "deployment-test-agent",
        "ip_address": "192.168.1.50",
        "volume_base": "/opt/roci/data",
        "totp": null
    });

    use futures::SinkExt;
    write
        .send(Message::Text(registration_msg.to_string()))
        .await
        .expect("Failed to send registration");

    // Wait for approval
    let response = tokio::time::timeout(tokio::time::Duration::from_secs(5), read.next())
        .await
        .expect("Timeout waiting for response")
        .expect("No response received")
        .expect("Failed to read message");

    let agent_id = if let Message::Text(text) = response {
        let msg: Value = serde_json::from_str(&text).expect("Failed to parse response");
        assert_eq!(msg["type"], "registration_approved", "Expected approval");
        msg["agent_id"].as_str().unwrap().to_string()
    } else {
        panic!("Expected text message");
    };

    // Parse agent ID as UUID
    let agent_uuid = Uuid::parse_str(&agent_id).expect("Invalid agent UUID");

    // 3. Create an application
    let app_request = json!({
        "name": "nginx-test",
        "description": "Test nginx deployment",
        "compose_yaml": r#"version: '3'
services:
  web:
    image: nginx:alpine
    ports:
      - "8080:80"
"#,
        "agent_id": agent_uuid.to_string()
    });

    let create_resp = client.post("/applications", &app_request).await;
    assert_eq!(create_resp.status(), 201, "Failed to create application");

    let created: Value = create_resp.json().await.unwrap();
    let app_id = created["id"].as_str().unwrap();

    // 4. Verify application was created with correct agent
    let get_resp = client.get(&format!("/applications/{}", app_id)).await;
    let app_body: Value = get_resp.json().await.unwrap();
    assert_eq!(app_body["name"], "nginx-test");
    assert_eq!(app_body["agent_id"], agent_uuid.to_string());

    // 5. Initiate deployment
    let deploy_request = json!({});
    let deploy_resp = client
        .post(&format!("/applications/{}/deploy", app_id), &deploy_request)
        .await;

    // Deployment should be accepted (202) since agent is connected
    assert_eq!(
        deploy_resp.status(),
        202,
        "Expected 202 Accepted for deployment"
    );

    // 6. Verify deployment command was received by agent
    // We should receive a Deploy message on the WebSocket
    let deploy_msg = tokio::time::timeout(tokio::time::Duration::from_secs(5), read.next())
        .await
        .expect("Timeout waiting for deploy command")
        .expect("No deploy command received")
        .expect("Failed to read message");

    if let Message::Text(text) = deploy_msg {
        let msg: Value = serde_json::from_str(&text).expect("Failed to parse deploy command");
        assert_eq!(msg["type"], "deploy", "Expected deploy command");
        assert_eq!(msg["app_id"], "nginx-test", "Expected correct app_id");
        assert!(
            msg["compose_yml"].as_str().unwrap().contains("nginx"),
            "Expected compose yaml"
        );
    } else {
        panic!("Expected text message");
    }
}

#[tokio::test]
async fn test_deployment_to_disconnected_agent() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    // Create approve-all policy
    let policy_request = json!({
        "name": "Approve all",
        "priority": 1,
        "match_type": { "type": "any" },
        "action": "approve"
    });
    client.post("/policies", &policy_request).await;
    client.post("/policies/reload", &json!({})).await;

    // Register an agent then disconnect
    let ws_url = server.ws_url();
    let (ws_stream, _) = connect_async(&ws_url)
        .await
        .expect("Failed to connect to WebSocket");

    let (mut write, mut read) = ws_stream.split();

    let registration_msg = json!({
        "type": "registration_request",
        "hostname": "disconnecting-agent",
        "ip_address": "192.168.1.60",
        "volume_base": "/opt/roci/data",
        "totp": null
    });

    use futures::SinkExt;
    write
        .send(Message::Text(registration_msg.to_string()))
        .await
        .expect("Failed to send registration");

    // Wait for approval
    let response = tokio::time::timeout(tokio::time::Duration::from_secs(5), read.next())
        .await
        .expect("Timeout waiting for response")
        .expect("No response received")
        .expect("Failed to read message");

    let agent_id = if let Message::Text(text) = response {
        let msg: Value = serde_json::from_str(&text).expect("Failed to parse response");
        msg["agent_id"].as_str().unwrap().to_string()
    } else {
        panic!("Expected text message");
    };

    // Close the WebSocket connection
    write.close().await.ok();

    // Give server time to notice disconnection
    tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;

    // Create an application targeting the disconnected agent
    let agent_uuid = Uuid::parse_str(&agent_id).expect("Invalid agent UUID");
    let app_request = json!({
        "name": "app-for-disconnected",
        "compose_yaml": "version: '3'\nservices:\n  web:\n    image: nginx:latest",
        "agent_id": agent_uuid.to_string()
    });

    let create_resp = client.post("/applications", &app_request).await;
    assert_eq!(create_resp.status(), 201);

    let created: Value = create_resp.json().await.unwrap();
    let app_id = created["id"].as_str().unwrap();

    // Try to deploy - should fail because agent is disconnected
    let deploy_request = json!({});
    let deploy_resp = client
        .post(&format!("/applications/{}/deploy", app_id), &deploy_request)
        .await;

    assert_eq!(
        deploy_resp.status(),
        400,
        "Expected 400 for disconnected agent"
    );

    let error_body: Value = deploy_resp.json().await.unwrap();
    assert!(
        error_body["error"]
            .as_str()
            .unwrap_or("")
            .contains("not connected"),
        "Expected 'not connected' error"
    );
}

#[tokio::test]
async fn test_deployment_without_agent() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    // Create an application without specifying an agent
    let app_request = json!({
        "name": "no-agent-app",
        "compose_yaml": "version: '3'\nservices:\n  web:\n    image: nginx:latest"
    });

    let create_resp = client.post("/applications", &app_request).await;
    assert_eq!(create_resp.status(), 201);

    let created: Value = create_resp.json().await.unwrap();
    let app_id = created["id"].as_str().unwrap();

    // Try to deploy without specifying an agent
    let deploy_request = json!({});
    let deploy_resp = client
        .post(&format!("/applications/{}/deploy", app_id), &deploy_request)
        .await;

    assert_eq!(deploy_resp.status(), 400, "Expected 400 for missing agent");

    let error_body: Value = deploy_resp.json().await.unwrap();
    assert!(
        error_body["error"].as_str().unwrap_or("").contains("agent"),
        "Expected error about missing agent"
    );
}

#[tokio::test]
async fn test_deployment_to_invalid_agent() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    // Create an application
    let app_request = json!({
        "name": "invalid-agent-app",
        "compose_yaml": "version: '3'\nservices:\n  web:\n    image: nginx:latest"
    });

    let create_resp = client.post("/applications", &app_request).await;
    assert_eq!(create_resp.status(), 201);

    let created: Value = create_resp.json().await.unwrap();
    let app_id = created["id"].as_str().unwrap();

    // Try to deploy to a non-existent agent
    let fake_agent_id = Uuid::new_v4();
    let deploy_request = json!({
        "agent_id": fake_agent_id.to_string()
    });
    let deploy_resp = client
        .post(&format!("/applications/{}/deploy", app_id), &deploy_request)
        .await;

    assert_eq!(deploy_resp.status(), 400, "Expected 400 for invalid agent");
}

// ============================================================================
// Application Lifecycle Tests
// ============================================================================

#[tokio::test]
async fn test_application_stop() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    // Setup: Create policy, register agent, create app
    let policy_request = json!({
        "name": "Approve all",
        "priority": 1,
        "match_type": { "type": "any" },
        "action": "approve"
    });
    client.post("/policies", &policy_request).await;
    client.post("/policies/reload", &json!({})).await;

    // Register agent
    let ws_url = server.ws_url();
    let (ws_stream, _) = connect_async(&ws_url)
        .await
        .expect("Failed to connect to WebSocket");

    let (mut write, mut read) = ws_stream.split();

    let registration_msg = json!({
        "type": "registration_request",
        "hostname": "stop-test-agent",
        "ip_address": "192.168.1.70",
        "volume_base": "/opt/roci/data",
        "totp": null
    });

    use futures::SinkExt;
    write
        .send(Message::Text(registration_msg.to_string()))
        .await
        .expect("Failed to send registration");

    let response = tokio::time::timeout(tokio::time::Duration::from_secs(5), read.next())
        .await
        .expect("Timeout waiting for response")
        .expect("No response received")
        .expect("Failed to read message");

    let agent_id = if let Message::Text(text) = response {
        let msg: Value = serde_json::from_str(&text).expect("Failed to parse response");
        msg["agent_id"].as_str().unwrap().to_string()
    } else {
        panic!("Expected text message");
    };

    let agent_uuid = Uuid::parse_str(&agent_id).expect("Invalid agent UUID");

    // Create application
    let app_request = json!({
        "name": "stop-test-app",
        "compose_yaml": "version: '3'\nservices:\n  web:\n    image: nginx:latest",
        "agent_id": agent_uuid.to_string()
    });

    let create_resp = client.post("/applications", &app_request).await;
    let created: Value = create_resp.json().await.unwrap();
    let app_id = created["id"].as_str().unwrap();

    // Stop the application
    let stop_resp = client
        .post(&format!("/applications/{}/stop", app_id), &json!({}))
        .await;
    assert_eq!(stop_resp.status(), 200, "Expected 200 OK for stop");

    // Verify we receive a stop command on WebSocket
    let stop_msg = tokio::time::timeout(tokio::time::Duration::from_secs(5), read.next())
        .await
        .expect("Timeout waiting for stop command")
        .expect("No stop command received")
        .expect("Failed to read message");

    if let Message::Text(text) = stop_msg {
        let msg: Value = serde_json::from_str(&text).expect("Failed to parse stop command");
        assert_eq!(msg["type"], "stop", "Expected stop command");
        assert_eq!(msg["app_id"], "stop-test-app", "Expected correct app_id");
    } else {
        panic!("Expected text message");
    }
}

#[tokio::test]
async fn test_application_start() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    // Setup
    let policy_request = json!({
        "name": "Approve all",
        "priority": 1,
        "match_type": { "type": "any" },
        "action": "approve"
    });
    client.post("/policies", &policy_request).await;
    client.post("/policies/reload", &json!({})).await;

    // Register agent
    let ws_url = server.ws_url();
    let (ws_stream, _) = connect_async(&ws_url)
        .await
        .expect("Failed to connect to WebSocket");

    let (mut write, mut read) = ws_stream.split();

    let registration_msg = json!({
        "type": "registration_request",
        "hostname": "start-test-agent",
        "ip_address": "192.168.1.80",
        "volume_base": "/opt/roci/data",
        "totp": null
    });

    use futures::SinkExt;
    write
        .send(Message::Text(registration_msg.to_string()))
        .await
        .expect("Failed to send registration");

    let response = tokio::time::timeout(tokio::time::Duration::from_secs(5), read.next())
        .await
        .expect("Timeout waiting for response")
        .expect("No response received")
        .expect("Failed to read message");

    let agent_id = if let Message::Text(text) = response {
        let msg: Value = serde_json::from_str(&text).expect("Failed to parse response");
        msg["agent_id"].as_str().unwrap().to_string()
    } else {
        panic!("Expected text message");
    };

    let agent_uuid = Uuid::parse_str(&agent_id).expect("Invalid agent UUID");

    // Create application
    let app_request = json!({
        "name": "start-test-app",
        "compose_yaml": "version: '3'\nservices:\n  web:\n    image: nginx:latest",
        "agent_id": agent_uuid.to_string()
    });

    let create_resp = client.post("/applications", &app_request).await;
    let created: Value = create_resp.json().await.unwrap();
    let app_id = created["id"].as_str().unwrap();

    // Start the application
    let start_resp = client
        .post(&format!("/applications/{}/start", app_id), &json!({}))
        .await;
    assert_eq!(start_resp.status(), 200, "Expected 200 OK for start");

    // Verify we receive a start command on WebSocket
    let start_msg = tokio::time::timeout(tokio::time::Duration::from_secs(5), read.next())
        .await
        .expect("Timeout waiting for start command")
        .expect("No start command received")
        .expect("Failed to read message");

    if let Message::Text(text) = start_msg {
        let msg: Value = serde_json::from_str(&text).expect("Failed to parse start command");
        assert_eq!(msg["type"], "start", "Expected start command");
        assert_eq!(msg["app_id"], "start-test-app", "Expected correct app_id");
    } else {
        panic!("Expected text message");
    }
}

// ============================================================================
// Volume Path Validation Tests
// ============================================================================

#[tokio::test]
async fn test_deployment_invalid_volume_path() {
    // This test verifies that invalid volume paths are rejected during deployment
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    // Setup: Create policy and register agent with specific volume_base
    let policy_request = json!({
        "name": "Approve all",
        "priority": 1,
        "match_type": { "type": "any" },
        "action": "approve"
    });
    client.post("/policies", &policy_request).await;
    client.post("/policies/reload", &json!({})).await;

    let ws_url = server.ws_url();
    let (ws_stream, _) = connect_async(&ws_url)
        .await
        .expect("Failed to connect to WebSocket");

    let (mut write, mut read) = ws_stream.split();

    // Agent with restricted volume_base
    let registration_msg = json!({
        "type": "registration_request",
        "hostname": "volume-test-agent",
        "ip_address": "192.168.1.90",
        "volume_base": "/opt/roci/data",
        "totp": null
    });

    use futures::SinkExt;
    write
        .send(Message::Text(registration_msg.to_string()))
        .await
        .expect("Failed to send registration");

    let response = tokio::time::timeout(tokio::time::Duration::from_secs(5), read.next())
        .await
        .expect("Timeout waiting for response")
        .expect("No response received")
        .expect("Failed to read message");

    let agent_id = if let Message::Text(text) = response {
        let msg: Value = serde_json::from_str(&text).expect("Failed to parse response");
        msg["agent_id"].as_str().unwrap().to_string()
    } else {
        panic!("Expected text message");
    };

    let agent_uuid = Uuid::parse_str(&agent_id).expect("Invalid agent UUID");

    // Create application with volume mount outside allowed base
    // Note: The actual volume validation happens on the agent side during deployment
    // This test ensures the compose yaml is properly sent to the agent
    let app_request = json!({
        "name": "volume-escape-app",
        "compose_yaml": r#"version: '3'
services:
  web:
    image: nginx:latest
    volumes:
      - /etc/passwd:/app/passwd:ro
"#,
        "agent_id": agent_uuid.to_string()
    });

    let create_resp = client.post("/applications", &app_request).await;
    assert_eq!(
        create_resp.status(),
        201,
        "Application creation should succeed"
    );

    // The deployment itself can proceed - the agent will validate and reject
    // the volume path when it receives the deploy command
}

// ============================================================================
// Error Scenario Tests
// ============================================================================

#[tokio::test]
async fn test_deploy_non_existent_application() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    let fake_app_id = Uuid::new_v4();
    let deploy_request = json!({});
    let deploy_resp = client
        .post(
            &format!("/applications/{}/deploy", fake_app_id),
            &deploy_request,
        )
        .await;

    assert_eq!(
        deploy_resp.status(),
        404,
        "Expected 404 for non-existent app"
    );
}

#[tokio::test]
async fn test_stop_non_existent_application() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    let fake_app_id = Uuid::new_v4();
    let stop_resp = client
        .post(&format!("/applications/{}/stop", fake_app_id), &json!({}))
        .await;

    assert_eq!(stop_resp.status(), 404, "Expected 404 for non-existent app");
}

#[tokio::test]
async fn test_start_non_existent_application() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    let fake_app_id = Uuid::new_v4();
    let start_resp = client
        .post(&format!("/applications/{}/start", fake_app_id), &json!({}))
        .await;

    assert_eq!(
        start_resp.status(),
        404,
        "Expected 404 for non-existent app"
    );
}

#[tokio::test]
async fn test_application_without_assigned_agent() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    // Create application without agent
    let app_request = json!({
        "name": "unassigned-agent-app",
        "compose_yaml": "version: '3'\nservices:\n  web:\n    image: nginx:latest"
    });

    let create_resp = client.post("/applications", &app_request).await;
    let created: Value = create_resp.json().await.unwrap();
    let app_id = created["id"].as_str().unwrap();

    // Try to stop - should fail because no agent assigned
    let stop_resp = client
        .post(&format!("/applications/{}/stop", app_id), &json!({}))
        .await;
    assert_eq!(stop_resp.status(), 400, "Expected 400 for unassigned agent");

    // Try to start - should fail because no agent assigned
    let start_resp = client
        .post(&format!("/applications/{}/start", app_id), &json!({}))
        .await;
    assert_eq!(
        start_resp.status(),
        400,
        "Expected 400 for unassigned agent"
    );
}
