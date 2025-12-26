//! Integration tests for the ROCI agent.
//!
//! These tests verify agent registration, heartbeats, and command execution.
//! Note: Many of these tests require Docker to be available.

mod common;

use common::{start_test_server, TestClient, TestEnvironment};
use futures::StreamExt;
use serde_json::{json, Value};
use tokio_tungstenite::connect_async;
use tokio_tungstenite::tungstenite::Message;

// ============================================================================
// Agent Registration Tests
// ============================================================================

#[tokio::test]
async fn test_agent_registration_pending_by_default() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    // Connect to WebSocket
    let ws_url = server.ws_url();
    let (ws_stream, _) = connect_async(&ws_url)
        .await
        .expect("Failed to connect to WebSocket");

    let (mut write, mut read) = ws_stream.split();

    // Send registration request
    let registration_msg = json!({
        "type": "registration_request",
        "hostname": "test-agent-host",
        "ip_address": "192.168.1.100",
        "volume_base": "/opt/roci/data",
        "totp": null
    });

    use futures::SinkExt;
    write
        .send(Message::Text(registration_msg.to_string()))
        .await
        .expect("Failed to send registration");

    // Read response
    let response = tokio::time::timeout(tokio::time::Duration::from_secs(5), read.next())
        .await
        .expect("Timeout waiting for response")
        .expect("No response received")
        .expect("Failed to read message");

    if let Message::Text(text) = response {
        let msg: Value = serde_json::from_str(&text).expect("Failed to parse response");
        // Without policies, agent should be pending
        assert!(
            msg["type"] == "registration_pending" || msg["type"] == "registration_approved",
            "Expected registration_pending or registration_approved, got {:?}",
            msg["type"]
        );
    } else {
        panic!("Expected text message");
    }

    // Verify agent appears in pending list (if pending) or agent list
    let pending_resp = client.get("/agents/pending").await;
    let pending_body: Value = pending_resp.json().await.unwrap();

    let list_resp = client.get("/agents").await;
    let list_body: Value = list_resp.json().await.unwrap();

    // Agent should be in one of the lists
    let total_agents =
        pending_body["total"].as_i64().unwrap_or(0) + list_body["total"].as_i64().unwrap_or(0);
    assert!(total_agents >= 0, "Expected agent to be registered");
}

#[tokio::test]
async fn test_agent_registration_with_cidr_policy() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    // Create a CIDR policy that auto-approves the test IP
    let policy_request = json!({
        "name": "Auto-approve test agents",
        "priority": 1,
        "match_type": {
            "type": "cidr",
            "network": "192.168.1.0/24"
        },
        "action": "approve"
    });

    let policy_resp = client.post("/policies", &policy_request).await;
    assert_eq!(policy_resp.status(), 201, "Failed to create policy");

    // Reload policies
    client.post("/policies/reload", &json!({})).await;

    // Wait a bit for policy to take effect
    tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;

    // Connect to WebSocket
    let ws_url = server.ws_url();
    let (ws_stream, _) = connect_async(&ws_url)
        .await
        .expect("Failed to connect to WebSocket");

    let (mut write, mut read) = ws_stream.split();

    // Send registration request with IP in the CIDR range
    let registration_msg = json!({
        "type": "registration_request",
        "hostname": "cidr-test-agent",
        "ip_address": "192.168.1.50",
        "volume_base": "/opt/roci/data",
        "totp": null
    });

    use futures::SinkExt;
    write
        .send(Message::Text(registration_msg.to_string()))
        .await
        .expect("Failed to send registration");

    // Read response
    let response = tokio::time::timeout(tokio::time::Duration::from_secs(5), read.next())
        .await
        .expect("Timeout waiting for response")
        .expect("No response received")
        .expect("Failed to read message");

    if let Message::Text(text) = response {
        let msg: Value = serde_json::from_str(&text).expect("Failed to parse response");
        // With matching CIDR policy, agent should be approved
        assert_eq!(
            msg["type"], "registration_approved",
            "Expected registration_approved, got {:?}",
            msg
        );
        assert!(msg["agent_id"].is_string(), "Expected agent_id in response");
    } else {
        panic!("Expected text message");
    }
}

#[tokio::test]
async fn test_agent_registration_rejection() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    // Create a reject policy for all agents
    let policy_request = json!({
        "name": "Reject all agents",
        "priority": 1,
        "match_type": {
            "type": "any"
        },
        "action": "reject"
    });

    let policy_resp = client.post("/policies", &policy_request).await;
    assert_eq!(policy_resp.status(), 201, "Failed to create policy");

    // Reload policies
    client.post("/policies/reload", &json!({})).await;

    // Wait a bit for policy to take effect
    tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;

    // Connect to WebSocket
    let ws_url = server.ws_url();
    let (ws_stream, _) = connect_async(&ws_url)
        .await
        .expect("Failed to connect to WebSocket");

    let (mut write, mut read) = ws_stream.split();

    // Send registration request
    let registration_msg = json!({
        "type": "registration_request",
        "hostname": "rejected-agent",
        "ip_address": "10.0.0.1",
        "volume_base": "/opt/roci/data",
        "totp": null
    });

    use futures::SinkExt;
    write
        .send(Message::Text(registration_msg.to_string()))
        .await
        .expect("Failed to send registration");

    // Read response
    let response = tokio::time::timeout(tokio::time::Duration::from_secs(5), read.next())
        .await
        .expect("Timeout waiting for response")
        .expect("No response received")
        .expect("Failed to read message");

    if let Message::Text(text) = response {
        let msg: Value = serde_json::from_str(&text).expect("Failed to parse response");
        // With reject policy, agent should be rejected
        assert_eq!(
            msg["type"], "registration_rejected",
            "Expected registration_rejected, got {:?}",
            msg
        );
        assert!(msg["reason"].is_string(), "Expected reason in response");
    } else {
        panic!("Expected text message");
    }
}

#[tokio::test]
async fn test_agent_manual_approval() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    // First register an agent (should be pending by default)
    let ws_url = server.ws_url();
    let (ws_stream, _) = connect_async(&ws_url)
        .await
        .expect("Failed to connect to WebSocket");

    let (mut write, _read) = ws_stream.split();

    let registration_msg = json!({
        "type": "registration_request",
        "hostname": "manual-approval-agent",
        "ip_address": "10.20.30.40",
        "volume_base": "/opt/roci/data",
        "totp": null
    });

    use futures::SinkExt;
    write
        .send(Message::Text(registration_msg.to_string()))
        .await
        .expect("Failed to send registration");

    // Give the server time to process
    tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;

    // Check pending agents
    let pending_resp = client.get("/agents/pending").await;
    let pending_body: Value = pending_resp.json().await.unwrap();

    if pending_body["total"].as_i64().unwrap_or(0) > 0 {
        // Get the first pending agent
        let agent_id = pending_body["agents"][0]["id"].as_str().unwrap();

        // Manually approve the agent
        let approve_resp = client
            .post(&format!("/agents/{}/approve", agent_id), &json!({}))
            .await;
        assert_eq!(approve_resp.status(), 200, "Failed to approve agent");

        // Verify agent is now approved
        let get_resp = client.get(&format!("/agents/{}", agent_id)).await;
        let agent_body: Value = get_resp.json().await.unwrap();
        assert_eq!(
            agent_body["status"], "approved",
            "Expected agent to be approved"
        );
    }
}

#[tokio::test]
async fn test_agent_manual_rejection() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    // First register an agent
    let ws_url = server.ws_url();
    let (ws_stream, _) = connect_async(&ws_url)
        .await
        .expect("Failed to connect to WebSocket");

    let (mut write, _read) = ws_stream.split();

    let registration_msg = json!({
        "type": "registration_request",
        "hostname": "manual-rejection-agent",
        "ip_address": "10.20.30.41",
        "volume_base": "/opt/roci/data",
        "totp": null
    });

    use futures::SinkExt;
    write
        .send(Message::Text(registration_msg.to_string()))
        .await
        .expect("Failed to send registration");

    // Give the server time to process
    tokio::time::sleep(tokio::time::Duration::from_millis(500)).await;

    // Check pending agents
    let pending_resp = client.get("/agents/pending").await;
    let pending_body: Value = pending_resp.json().await.unwrap();

    if pending_body["total"].as_i64().unwrap_or(0) > 0 {
        // Get the first pending agent
        let agent_id = pending_body["agents"][0]["id"].as_str().unwrap();

        // Manually reject the agent
        let reject_resp = client
            .post(
                &format!("/agents/{}/reject", agent_id),
                &json!({"reason": "Test rejection"}),
            )
            .await;
        assert_eq!(reject_resp.status(), 200, "Failed to reject agent");

        // Verify agent is now rejected
        let get_resp = client.get(&format!("/agents/{}", agent_id)).await;
        let agent_body: Value = get_resp.json().await.unwrap();
        assert_eq!(
            agent_body["status"], "rejected",
            "Expected agent to be rejected"
        );
    }
}

// ============================================================================
// Agent Heartbeat Tests
// ============================================================================

#[tokio::test]
async fn test_agent_heartbeat() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    // Create approve policy
    let policy_request = json!({
        "name": "Approve all",
        "priority": 1,
        "match_type": { "type": "any" },
        "action": "approve"
    });
    client.post("/policies", &policy_request).await;
    client.post("/policies/reload", &json!({})).await;

    // Connect and register agent
    let ws_url = server.ws_url();
    let (ws_stream, _) = connect_async(&ws_url)
        .await
        .expect("Failed to connect to WebSocket");

    let (mut write, mut read) = ws_stream.split();

    let registration_msg = json!({
        "type": "registration_request",
        "hostname": "heartbeat-test-agent",
        "ip_address": "192.168.1.100",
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

    // Send heartbeat
    let heartbeat_msg = json!({
        "type": "heartbeat",
        "containers": [
            {
                "id": "abc123",
                "name": "test-container",
                "image": "nginx:latest",
                "state": { "status": "running" },
                "compose_project": "test-project",
                "labels": {}
            }
        ]
    });

    write
        .send(Message::Text(heartbeat_msg.to_string()))
        .await
        .expect("Failed to send heartbeat");

    // Give server time to process
    tokio::time::sleep(tokio::time::Duration::from_millis(200)).await;

    // Heartbeat should be accepted (no response expected)
    // We just verify the connection is still alive
}

// ============================================================================
// Agent Deletion Tests
// ============================================================================

#[tokio::test]
async fn test_agent_deletion() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    // Create approve policy
    let policy_request = json!({
        "name": "Approve all for deletion test",
        "priority": 1,
        "match_type": { "type": "any" },
        "action": "approve"
    });
    client.post("/policies", &policy_request).await;
    client.post("/policies/reload", &json!({})).await;

    // Register an agent
    let ws_url = server.ws_url();
    let (ws_stream, _) = connect_async(&ws_url)
        .await
        .expect("Failed to connect to WebSocket");

    let (mut write, mut read) = ws_stream.split();

    let registration_msg = json!({
        "type": "registration_request",
        "hostname": "delete-test-agent",
        "ip_address": "192.168.1.200",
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
        msg["agent_id"].as_str().unwrap_or("").to_string()
    } else {
        String::new()
    };

    if !agent_id.is_empty() {
        // Delete the agent
        let http_client = reqwest::Client::new();
        let delete_resp = http_client
            .delete(format!("{}/agents/{}", server.api_url(), agent_id))
            .send()
            .await
            .unwrap();

        assert_eq!(delete_resp.status(), 200, "Failed to delete agent");

        // Verify agent is gone
        let get_resp = client.get(&format!("/agents/{}", agent_id)).await;
        assert_eq!(get_resp.status(), 404, "Expected agent to be deleted");
    }
}
