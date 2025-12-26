//! Integration tests for the bootstrap wizard.
//!
//! These tests verify the bootstrap mode endpoints work correctly.

mod common;

use std::net::TcpListener;
use std::thread::JoinHandle as ThreadJoinHandle;

/// Handle for a running bootstrap server.
struct BootstrapServerHandle {
    url: String,
    _handle: ThreadJoinHandle<()>,
}

/// Find an available port for testing.
fn find_available_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .expect("Failed to bind to port")
        .local_addr()
        .expect("Failed to get local address")
        .port()
}

/// Start a bootstrap server on a random port.
async fn start_bootstrap_server() -> BootstrapServerHandle {
    let port = find_available_port();
    let url = format!("http://127.0.0.1:{}", port);

    // Start server in a separate thread with its own runtime
    let handle = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("Failed to create tokio runtime for bootstrap server");

        rt.block_on(async {
            let config = roci::BootstrapConfig { port };
            if let Err(e) = roci::bootstrap::run_bootstrap(config).await {
                eprintln!("Bootstrap server error: {}", e);
            }
        });
    });

    // Wait for server to be ready
    let client = reqwest::Client::new();
    for i in 0..50 {
        match client.get(&url).send().await {
            Ok(resp) if resp.status().is_success() || resp.status().is_redirection() => {
                break;
            }
            _ => {
                if i == 49 {
                    panic!("Bootstrap server failed to start");
                }
                tokio::time::sleep(tokio::time::Duration::from_millis(100)).await;
            }
        }
    }

    BootstrapServerHandle {
        url,
        _handle: handle,
    }
}

#[tokio::test]
async fn test_bootstrap_index_page() {
    let server = start_bootstrap_server().await;
    let client = reqwest::Client::new();

    let resp = client.get(&server.url).send().await.unwrap();

    // Bootstrap index should redirect or return OK
    assert!(
        resp.status().is_success() || resp.status().is_redirection(),
        "Expected success or redirect, got {}",
        resp.status()
    );
}

#[tokio::test]
async fn test_bootstrap_step1_get() {
    let server = start_bootstrap_server().await;
    let client = reqwest::Client::new();

    let resp = client
        .get(format!("{}/step/1", server.url))
        .send()
        .await
        .unwrap();

    assert!(
        resp.status().is_success(),
        "Expected success, got {}",
        resp.status()
    );
    let body = resp.text().await.unwrap();

    // Step 1 is the domain configuration page
    assert!(
        body.contains("Domain") || body.contains("domain") || body.contains("Step 1"),
        "Expected domain configuration page"
    );
}

#[tokio::test]
async fn test_bootstrap_step2_get() {
    let server = start_bootstrap_server().await;
    let client = reqwest::Client::new();

    let resp = client
        .get(format!("{}/step/2", server.url))
        .send()
        .await
        .unwrap();

    // Step 2 is the admin configuration page
    // It might redirect if step 1 isn't complete, or show the form
    assert!(
        resp.status().is_success() || resp.status().is_redirection(),
        "Expected success or redirect, got {}",
        resp.status()
    );
}

#[tokio::test]
async fn test_bootstrap_step3_get() {
    let server = start_bootstrap_server().await;
    let client = reqwest::Client::new();

    let resp = client
        .get(format!("{}/step/3", server.url))
        .send()
        .await
        .unwrap();

    // Step 3 is the TOTP configuration page
    assert!(
        resp.status().is_success() || resp.status().is_redirection(),
        "Expected success or redirect, got {}",
        resp.status()
    );
}

#[tokio::test]
async fn test_bootstrap_step4_get() {
    let server = start_bootstrap_server().await;
    let client = reqwest::Client::new();

    let resp = client
        .get(format!("{}/step/4", server.url))
        .send()
        .await
        .unwrap();

    // Step 4 is the deploy page
    assert!(
        resp.status().is_success() || resp.status().is_redirection(),
        "Expected success or redirect, got {}",
        resp.status()
    );
}

#[tokio::test]
async fn test_bootstrap_step5_get() {
    let server = start_bootstrap_server().await;
    let client = reqwest::Client::new();

    let resp = client
        .get(format!("{}/step/5", server.url))
        .send()
        .await
        .unwrap();

    // Step 5 is the completion page
    assert!(
        resp.status().is_success() || resp.status().is_redirection(),
        "Expected success or redirect, got {}",
        resp.status()
    );
}

#[tokio::test]
async fn test_bootstrap_step1_submit_valid() {
    let server = start_bootstrap_server().await;
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();

    // Submit step 1 with a valid domain
    let resp = client
        .post(format!("{}/step/1", server.url))
        .form(&[("domain", "test.example.com")])
        .send()
        .await
        .unwrap();

    // Should redirect to step 2 on success
    assert!(
        resp.status().is_redirection() || resp.status().is_success(),
        "Expected redirect or success, got {}",
        resp.status()
    );
}

#[tokio::test]
async fn test_bootstrap_invalid_step_navigation() {
    let server = start_bootstrap_server().await;
    let client = reqwest::Client::new();

    // Try to access a non-existent step
    let resp = client
        .get(format!("{}/step/99", server.url))
        .send()
        .await
        .unwrap();

    // Should return 404 for invalid step
    assert!(
        resp.status() == reqwest::StatusCode::NOT_FOUND || resp.status().is_redirection(),
        "Expected 404 or redirect, got {}",
        resp.status()
    );
}
