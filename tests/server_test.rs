//! Integration tests for the ROCI server.
//!
//! These tests verify the server API endpoints work correctly,
//! including health checks, agent management, application management,
//! and policy management.

mod common;

use common::{start_test_server, TestClient, TestEnvironment};
use serde_json::{json, Value};
use uuid::Uuid;

// ============================================================================
// Health Endpoint Tests
// ============================================================================

#[tokio::test]
async fn test_health_endpoint() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    let resp = client.get("/health").await;

    assert_eq!(resp.status(), 200, "Expected 200 OK");

    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["status"], "ok", "Expected status 'ok'");
    assert!(body["version"].is_string(), "Expected version string");
    assert!(body["uptime_secs"].is_number(), "Expected uptime number");
    assert!(body["agents"].is_number(), "Expected agents count");
}

#[tokio::test]
async fn test_health_lite_endpoint() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    let resp = client.get("/health/lite").await;

    assert_eq!(resp.status(), 200, "Expected 200 OK");

    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["status"], "ok", "Expected status 'ok'");
    assert!(body["version"].is_string(), "Expected version string");
}

// ============================================================================
// Agent Endpoint Tests
// ============================================================================

#[tokio::test]
async fn test_agent_list_empty() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    let resp = client.get("/agents").await;

    assert_eq!(resp.status(), 200, "Expected 200 OK");

    let body: Value = resp.json().await.unwrap();
    assert!(body["agents"].is_array(), "Expected agents array");
    assert_eq!(body["total"], 0, "Expected 0 agents");
}

#[tokio::test]
async fn test_agent_get_not_found() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    let fake_id = Uuid::new_v4();
    let resp = client.get(&format!("/agents/{}", fake_id)).await;

    assert_eq!(resp.status(), 404, "Expected 404 Not Found");

    let body: Value = resp.json().await.unwrap();
    assert!(body["error"].is_string(), "Expected error message");
}

#[tokio::test]
async fn test_agent_pending_list_empty() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    let resp = client.get("/agents/pending").await;

    assert_eq!(resp.status(), 200, "Expected 200 OK");

    let body: Value = resp.json().await.unwrap();
    assert!(body["agents"].is_array(), "Expected agents array");
    assert_eq!(body["total"], 0, "Expected 0 pending agents");
}

#[tokio::test]
async fn test_agent_approve_not_found() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    let fake_id = Uuid::new_v4();
    let resp = client
        .post(&format!("/agents/{}/approve", fake_id), &json!({}))
        .await;

    assert_eq!(resp.status(), 404, "Expected 404 Not Found");
}

#[tokio::test]
async fn test_agent_reject_not_found() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    let fake_id = Uuid::new_v4();
    let resp = client
        .post(
            &format!("/agents/{}/reject", fake_id),
            &json!({"reason": "Test rejection"}),
        )
        .await;

    assert_eq!(resp.status(), 404, "Expected 404 Not Found");
}

#[tokio::test]
async fn test_agent_delete_not_found() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;

    let fake_id = Uuid::new_v4();
    let client = reqwest::Client::new();
    let resp = client
        .delete(format!("{}/agents/{}", server.api_url(), fake_id))
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 404, "Expected 404 Not Found");
}

// ============================================================================
// Application Endpoint Tests
// ============================================================================

#[tokio::test]
async fn test_application_list_empty() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    let resp = client.get("/applications").await;

    assert_eq!(resp.status(), 200, "Expected 200 OK");

    let body: Value = resp.json().await.unwrap();
    assert!(
        body["applications"].is_array(),
        "Expected applications array"
    );
    assert_eq!(body["total"], 0, "Expected 0 applications");
}

#[tokio::test]
async fn test_application_create() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    let app_request = json!({
        "name": "test-app",
        "description": "Test application",
        "compose_yaml": "version: '3'\nservices:\n  web:\n    image: nginx:latest"
    });

    let resp = client.post("/applications", &app_request).await;

    assert_eq!(resp.status(), 201, "Expected 201 Created");

    let body: Value = resp.json().await.unwrap();
    assert!(body["id"].is_string(), "Expected id string");
    assert_eq!(body["name"], "test-app", "Expected name to match");
    assert_eq!(
        body["description"], "Test application",
        "Expected description to match"
    );
    assert_eq!(body["status"], "stopped", "Expected status to be stopped");
}

#[tokio::test]
async fn test_application_create_duplicate_name() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    let app_request = json!({
        "name": "duplicate-app",
        "compose_yaml": "version: '3'\nservices:\n  web:\n    image: nginx:latest"
    });

    // Create first app
    let resp = client.post("/applications", &app_request).await;
    assert_eq!(resp.status(), 201, "Expected 201 Created for first app");

    // Try to create duplicate
    let resp = client.post("/applications", &app_request).await;
    assert_eq!(resp.status(), 409, "Expected 409 Conflict for duplicate");
}

#[tokio::test]
async fn test_application_create_empty_name() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    let app_request = json!({
        "name": "",
        "compose_yaml": "version: '3'\nservices:\n  web:\n    image: nginx:latest"
    });

    let resp = client.post("/applications", &app_request).await;

    assert_eq!(resp.status(), 400, "Expected 400 Bad Request");

    let body: Value = resp.json().await.unwrap();
    assert!(body["error"].is_string(), "Expected error message");
}

#[tokio::test]
async fn test_application_create_empty_compose() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    let app_request = json!({
        "name": "empty-compose-app",
        "compose_yaml": ""
    });

    let resp = client.post("/applications", &app_request).await;

    assert_eq!(resp.status(), 400, "Expected 400 Bad Request");
}

#[tokio::test]
async fn test_application_get() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    // Create an app first
    let app_request = json!({
        "name": "get-test-app",
        "compose_yaml": "version: '3'\nservices:\n  web:\n    image: nginx:latest"
    });
    let create_resp = client.post("/applications", &app_request).await;
    let created: Value = create_resp.json().await.unwrap();
    let app_id = created["id"].as_str().unwrap();

    // Get the app
    let resp = client.get(&format!("/applications/{}", app_id)).await;

    assert_eq!(resp.status(), 200, "Expected 200 OK");

    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["name"], "get-test-app", "Expected name to match");
}

#[tokio::test]
async fn test_application_get_not_found() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    let fake_id = Uuid::new_v4();
    let resp = client.get(&format!("/applications/{}", fake_id)).await;

    assert_eq!(resp.status(), 404, "Expected 404 Not Found");
}

#[tokio::test]
async fn test_application_update() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    // Create an app first
    let app_request = json!({
        "name": "update-test-app",
        "compose_yaml": "version: '3'\nservices:\n  web:\n    image: nginx:latest"
    });
    let create_resp = client.post("/applications", &app_request).await;
    let created: Value = create_resp.json().await.unwrap();
    let app_id = created["id"].as_str().unwrap();

    // Update the app
    let update_request = json!({
        "description": "Updated description"
    });
    let resp = client
        .put(&format!("/applications/{}", app_id), &update_request)
        .await;

    assert_eq!(resp.status(), 200, "Expected 200 OK");

    // Verify the update
    let get_resp = client.get(&format!("/applications/{}", app_id)).await;
    let body: Value = get_resp.json().await.unwrap();
    assert_eq!(
        body["description"], "Updated description",
        "Expected description to be updated"
    );
}

#[tokio::test]
async fn test_application_delete() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    // Create an app first
    let app_request = json!({
        "name": "delete-test-app",
        "compose_yaml": "version: '3'\nservices:\n  web:\n    image: nginx:latest"
    });
    let create_resp = client.post("/applications", &app_request).await;
    let created: Value = create_resp.json().await.unwrap();
    let app_id = created["id"].as_str().unwrap();

    // Delete the app
    let delete_request = json!({
        "confirm_name": "delete-test-app"
    });
    let resp = client
        .delete(&format!("/applications/{}", app_id), &delete_request)
        .await;

    assert_eq!(resp.status(), 200, "Expected 200 OK");

    // Verify deletion
    let get_resp = client.get(&format!("/applications/{}", app_id)).await;
    assert_eq!(
        get_resp.status(),
        404,
        "Expected 404 Not Found after deletion"
    );
}

#[tokio::test]
async fn test_application_delete_wrong_confirmation() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    // Create an app first
    let app_request = json!({
        "name": "confirm-delete-app",
        "compose_yaml": "version: '3'\nservices:\n  web:\n    image: nginx:latest"
    });
    let create_resp = client.post("/applications", &app_request).await;
    let created: Value = create_resp.json().await.unwrap();
    let app_id = created["id"].as_str().unwrap();

    // Try to delete with wrong confirmation
    let delete_request = json!({
        "confirm_name": "wrong-name"
    });
    let resp = client
        .delete(&format!("/applications/{}", app_id), &delete_request)
        .await;

    assert_eq!(resp.status(), 400, "Expected 400 Bad Request");
}

#[tokio::test]
async fn test_application_deploy_no_agent() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    // Create an app first
    let app_request = json!({
        "name": "deploy-no-agent-app",
        "compose_yaml": "version: '3'\nservices:\n  web:\n    image: nginx:latest"
    });
    let create_resp = client.post("/applications", &app_request).await;
    let created: Value = create_resp.json().await.unwrap();
    let app_id = created["id"].as_str().unwrap();

    // Try to deploy without specifying an agent
    let deploy_request = json!({});
    let resp = client
        .post(&format!("/applications/{}/deploy", app_id), &deploy_request)
        .await;

    assert_eq!(resp.status(), 400, "Expected 400 Bad Request");
}

// ============================================================================
// Policy Endpoint Tests
// ============================================================================

#[tokio::test]
async fn test_policy_list_empty() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    let resp = client.get("/policies").await;

    assert_eq!(resp.status(), 200, "Expected 200 OK");

    let body: Value = resp.json().await.unwrap();
    assert!(body["policies"].is_array(), "Expected policies array");
}

#[tokio::test]
async fn test_policy_create_cidr() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    let policy_request = json!({
        "name": "Allow local network",
        "priority": 10,
        "match_type": {
            "type": "cidr",
            "network": "192.168.1.0/24"
        },
        "action": "approve"
    });

    let resp = client.post("/policies", &policy_request).await;

    assert_eq!(resp.status(), 201, "Expected 201 Created");

    let body: Value = resp.json().await.unwrap();
    assert!(body["id"].is_string(), "Expected id string");
    assert_eq!(
        body["name"], "Allow local network",
        "Expected name to match"
    );
    assert_eq!(body["priority"], 10, "Expected priority to match");
    assert_eq!(body["action"], "approve", "Expected action to match");
    assert!(
        body["enabled"].as_bool().unwrap(),
        "Expected policy to be enabled"
    );
}

#[tokio::test]
async fn test_policy_create_reject() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    let policy_request = json!({
        "name": "Reject external",
        "priority": 100,
        "match_type": {
            "type": "any"
        },
        "action": "reject"
    });

    let resp = client.post("/policies", &policy_request).await;

    assert_eq!(resp.status(), 201, "Expected 201 Created");

    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["action"], "reject", "Expected action to be reject");
}

#[tokio::test]
async fn test_policy_create_invalid_cidr() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    let policy_request = json!({
        "name": "Invalid CIDR policy",
        "priority": 10,
        "match_type": {
            "type": "cidr",
            "network": "not-a-cidr"
        },
        "action": "approve"
    });

    let resp = client.post("/policies", &policy_request).await;

    assert_eq!(resp.status(), 400, "Expected 400 Bad Request");
}

#[tokio::test]
async fn test_policy_create_empty_name() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    let policy_request = json!({
        "name": "",
        "priority": 10,
        "match_type": {
            "type": "any"
        },
        "action": "approve"
    });

    let resp = client.post("/policies", &policy_request).await;

    assert_eq!(resp.status(), 400, "Expected 400 Bad Request");
}

#[tokio::test]
async fn test_policy_get() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    // Create a policy first
    let policy_request = json!({
        "name": "Get test policy",
        "priority": 50,
        "match_type": {
            "type": "any"
        },
        "action": "pending"
    });
    let create_resp = client.post("/policies", &policy_request).await;
    let created: Value = create_resp.json().await.unwrap();
    let policy_id = created["id"].as_str().unwrap();

    // Get the policy
    let resp = client.get(&format!("/policies/{}", policy_id)).await;

    assert_eq!(resp.status(), 200, "Expected 200 OK");

    let body: Value = resp.json().await.unwrap();
    assert_eq!(body["name"], "Get test policy", "Expected name to match");
}

#[tokio::test]
async fn test_policy_get_not_found() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    let fake_id = Uuid::new_v4();
    let resp = client.get(&format!("/policies/{}", fake_id)).await;

    assert_eq!(resp.status(), 404, "Expected 404 Not Found");
}

#[tokio::test]
async fn test_policy_update_priority() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    // Create a policy first
    let policy_request = json!({
        "name": "Priority update test",
        "priority": 50,
        "match_type": {
            "type": "any"
        },
        "action": "pending"
    });
    let create_resp = client.post("/policies", &policy_request).await;
    let created: Value = create_resp.json().await.unwrap();
    let policy_id = created["id"].as_str().unwrap();

    // Update priority
    let update_request = json!({
        "priority": 25
    });
    let resp = client
        .put(
            &format!("/policies/{}/priority", policy_id),
            &update_request,
        )
        .await;

    assert_eq!(resp.status(), 200, "Expected 200 OK");
}

#[tokio::test]
async fn test_policy_enable_disable() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    // Create an enabled policy
    let policy_request = json!({
        "name": "Enable/disable test",
        "priority": 50,
        "match_type": {
            "type": "any"
        },
        "action": "pending",
        "enabled": true
    });
    let create_resp = client.post("/policies", &policy_request).await;
    let created: Value = create_resp.json().await.unwrap();
    let policy_id = created["id"].as_str().unwrap();
    assert!(
        created["enabled"].as_bool().unwrap(),
        "Expected policy to be enabled"
    );

    // Disable the policy
    let resp = client
        .post(&format!("/policies/{}/disable", policy_id), &json!({}))
        .await;
    assert_eq!(resp.status(), 200, "Expected 200 OK for disable");

    // Verify disabled
    let get_resp = client.get(&format!("/policies/{}", policy_id)).await;
    let body: Value = get_resp.json().await.unwrap();
    assert!(
        !body["enabled"].as_bool().unwrap(),
        "Expected policy to be disabled"
    );

    // Enable the policy
    let resp = client
        .post(&format!("/policies/{}/enable", policy_id), &json!({}))
        .await;
    assert_eq!(resp.status(), 200, "Expected 200 OK for enable");

    // Verify enabled
    let get_resp = client.get(&format!("/policies/{}", policy_id)).await;
    let body: Value = get_resp.json().await.unwrap();
    assert!(
        body["enabled"].as_bool().unwrap(),
        "Expected policy to be enabled"
    );
}

#[tokio::test]
async fn test_policy_delete() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    // Create a policy first
    let policy_request = json!({
        "name": "Delete test policy",
        "priority": 50,
        "match_type": {
            "type": "any"
        },
        "action": "pending"
    });
    let create_resp = client.post("/policies", &policy_request).await;
    let created: Value = create_resp.json().await.unwrap();
    let policy_id = created["id"].as_str().unwrap();

    // Delete the policy
    let http_client = reqwest::Client::new();
    let resp = http_client
        .delete(format!("{}/policies/{}", server.api_url(), policy_id))
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200, "Expected 200 OK");

    // Verify deletion
    let get_resp = client.get(&format!("/policies/{}", policy_id)).await;
    assert_eq!(
        get_resp.status(),
        404,
        "Expected 404 Not Found after deletion"
    );
}

#[tokio::test]
async fn test_policy_reload() {
    let env = TestEnvironment::new().await;
    let server = start_test_server(&env).await;
    let client = TestClient::new(&server);

    let resp = client.post("/policies/reload", &json!({})).await;

    assert_eq!(resp.status(), 200, "Expected 200 OK");

    let body: Value = resp.json().await.unwrap();
    assert_eq!(
        body["message"], "Policies reloaded",
        "Expected success message"
    );
}
