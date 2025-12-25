//! HTTP handlers for the bootstrap wizard.

use actix_web::{web, HttpResponse};
use askama::Template;
use serde::Deserialize;

use super::state::SharedWizardState;

/// Version string for templates
const VERSION: &str = env!("CARGO_PKG_VERSION");

// =============================================================================
// Index Page
// =============================================================================

#[derive(Template)]
#[template(path = "bootstrap/index.html")]
struct IndexTemplate {
    version: &'static str,
}

/// Handle GET / - Welcome page
pub async fn index() -> HttpResponse {
    let template = IndexTemplate { version: VERSION };
    match template.render() {
        Ok(body) => HttpResponse::Ok().content_type("text/html").body(body),
        Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
    }
}

// =============================================================================
// Step 1: Domain Configuration
// =============================================================================

#[derive(Template)]
#[template(path = "bootstrap/step1_domain.html")]
struct Step1Template {
    version: &'static str,
    domain: String,
    error: Option<String>,
}

/// Handle GET /step/1 - Domain configuration form
pub async fn step1(state: web::Data<SharedWizardState>) -> HttpResponse {
    let wizard = state.read().await;
    let template = Step1Template {
        version: VERSION,
        domain: wizard.domain.clone().unwrap_or_default(),
        error: None,
    };
    match template.render() {
        Ok(body) => HttpResponse::Ok().content_type("text/html").body(body),
        Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
    }
}

#[derive(Deserialize)]
pub struct Step1Form {
    domain: String,
}

/// Handle POST /step/1 - Process domain configuration
pub async fn step1_submit(
    state: web::Data<SharedWizardState>,
    form: web::Form<Step1Form>,
) -> HttpResponse {
    let domain = form.domain.trim().to_string();

    // Validate domain
    if domain.is_empty() {
        let template = Step1Template {
            version: VERSION,
            domain,
            error: Some("Domain or IP address is required.".to_string()),
        };
        return match template.render() {
            Ok(body) => HttpResponse::BadRequest().content_type("text/html").body(body),
            Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
        };
    }

    // Basic validation: must look like a domain or IP
    let is_valid = domain.contains('.')
        || domain == "localhost"
        || domain.parse::<std::net::IpAddr>().is_ok();

    if !is_valid {
        let template = Step1Template {
            version: VERSION,
            domain,
            error: Some("Please enter a valid domain name or IP address.".to_string()),
        };
        return match template.render() {
            Ok(body) => HttpResponse::BadRequest().content_type("text/html").body(body),
            Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
        };
    }

    // Save to state
    {
        let mut wizard = state.write().await;
        wizard.domain = Some(domain);
    }

    // Redirect to step 2
    HttpResponse::SeeOther()
        .insert_header(("Location", "/step/2"))
        .finish()
}

// =============================================================================
// Step 2: Admin Account
// =============================================================================

#[derive(Template)]
#[template(path = "bootstrap/step2_admin.html")]
struct Step2Template {
    version: &'static str,
    username: String,
    error: Option<String>,
}

/// Handle GET /step/2 - Admin account form
pub async fn step2(state: web::Data<SharedWizardState>) -> HttpResponse {
    let wizard = state.read().await;

    // Redirect back if step 1 not complete
    if !wizard.step1_complete() {
        return HttpResponse::SeeOther()
            .insert_header(("Location", "/step/1"))
            .finish();
    }

    let template = Step2Template {
        version: VERSION,
        username: wizard.admin_username.clone().unwrap_or_default(),
        error: None,
    };
    match template.render() {
        Ok(body) => HttpResponse::Ok().content_type("text/html").body(body),
        Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
    }
}

#[derive(Deserialize)]
pub struct Step2Form {
    username: String,
    password: String,
    password_confirm: String,
}

/// Handle POST /step/2 - Process admin account
pub async fn step2_submit(
    state: web::Data<SharedWizardState>,
    form: web::Form<Step2Form>,
) -> HttpResponse {
    let username = form.username.trim().to_string();
    let password = form.password.clone();
    let password_confirm = form.password_confirm.clone();

    // Validate username
    if username.len() < 3 {
        let template = Step2Template {
            version: VERSION,
            username,
            error: Some("Username must be at least 3 characters.".to_string()),
        };
        return match template.render() {
            Ok(body) => HttpResponse::BadRequest().content_type("text/html").body(body),
            Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
        };
    }

    // Validate password length
    if password.len() < 12 {
        let template = Step2Template {
            version: VERSION,
            username,
            error: Some("Password must be at least 12 characters.".to_string()),
        };
        return match template.render() {
            Ok(body) => HttpResponse::BadRequest().content_type("text/html").body(body),
            Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
        };
    }

    // Validate passwords match
    if password != password_confirm {
        let template = Step2Template {
            version: VERSION,
            username,
            error: Some("Passwords do not match.".to_string()),
        };
        return match template.render() {
            Ok(body) => HttpResponse::BadRequest().content_type("text/html").body(body),
            Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
        };
    }

    // Save to state
    {
        let mut wizard = state.write().await;
        wizard.admin_username = Some(username);
        wizard.admin_password = Some(password);

        // Generate TOTP secret for next step
        // For now, use a placeholder - in a real implementation we'd use totp-rs
        wizard.totp_secret = Some(generate_totp_secret());
    }

    // Redirect to step 3
    HttpResponse::SeeOther()
        .insert_header(("Location", "/step/3"))
        .finish()
}

// =============================================================================
// Step 3: TOTP Setup
// =============================================================================

#[derive(Template)]
#[template(path = "bootstrap/step3_totp.html")]
struct Step3Template {
    version: &'static str,
    totp_secret: String,
    qr_code_svg: String,
    error: Option<String>,
}

/// Handle GET /step/3 - TOTP setup form
pub async fn step3(state: web::Data<SharedWizardState>) -> HttpResponse {
    let wizard = state.read().await;

    // Redirect back if step 2 not complete
    if !wizard.step2_complete() {
        return HttpResponse::SeeOther()
            .insert_header(("Location", "/step/2"))
            .finish();
    }

    let totp_secret = wizard.totp_secret.clone().unwrap_or_default();

    // Generate a simple placeholder QR code SVG
    // In a real implementation, we'd generate an actual QR code
    let qr_code_svg = generate_placeholder_qr();

    let template = Step3Template {
        version: VERSION,
        totp_secret,
        qr_code_svg,
        error: None,
    };
    match template.render() {
        Ok(body) => HttpResponse::Ok().content_type("text/html").body(body),
        Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
    }
}

#[derive(Deserialize)]
pub struct Step3Form {
    totp_code: String,
}

/// Handle POST /step/3 - Verify TOTP code
pub async fn step3_submit(
    state: web::Data<SharedWizardState>,
    form: web::Form<Step3Form>,
) -> HttpResponse {
    let totp_code = form.totp_code.trim().to_string();

    // For now, accept any 6-digit code
    // In a real implementation, we'd validate against the TOTP secret
    if totp_code.len() != 6 || !totp_code.chars().all(|c| c.is_ascii_digit()) {
        let wizard = state.read().await;
        let totp_secret = wizard.totp_secret.clone().unwrap_or_default();
        let qr_code_svg = generate_placeholder_qr();

        let template = Step3Template {
            version: VERSION,
            totp_secret,
            qr_code_svg,
            error: Some("Please enter a valid 6-digit code.".to_string()),
        };
        return match template.render() {
            Ok(body) => HttpResponse::BadRequest().content_type("text/html").body(body),
            Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
        };
    }

    // Mark TOTP as confirmed
    {
        let mut wizard = state.write().await;
        wizard.totp_confirmed = true;
    }

    // Redirect to step 4
    HttpResponse::SeeOther()
        .insert_header(("Location", "/step/4"))
        .finish()
}

// =============================================================================
// Step 4: Deploy
// =============================================================================

#[derive(Template)]
#[template(path = "bootstrap/step4_deploy.html")]
struct Step4Template {
    version: &'static str,
    domain: String,
    username: String,
    error: Option<String>,
}

/// Handle GET /step/4 - Deploy confirmation page
pub async fn step4(state: web::Data<SharedWizardState>) -> HttpResponse {
    let wizard = state.read().await;

    // Redirect back if step 3 not complete
    if !wizard.step3_complete() {
        return HttpResponse::SeeOther()
            .insert_header(("Location", "/step/3"))
            .finish();
    }

    let template = Step4Template {
        version: VERSION,
        domain: wizard.domain.clone().unwrap_or_default(),
        username: wizard.admin_username.clone().unwrap_or_default(),
        error: None,
    };
    match template.render() {
        Ok(body) => HttpResponse::Ok().content_type("text/html").body(body),
        Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
    }
}

/// Handle POST /step/4 - Execute deployment
pub async fn step4_submit(state: web::Data<SharedWizardState>) -> HttpResponse {
    // Generate placeholder credentials
    // In a real implementation, we'd actually deploy the stack
    let client_id = generate_client_id();
    let client_secret = generate_client_secret();

    {
        let mut wizard = state.write().await;
        wizard.infisical_client_id = Some(client_id);
        wizard.infisical_client_secret = Some(client_secret);
        wizard.deployed = true;
    }

    // Redirect to step 5
    HttpResponse::SeeOther()
        .insert_header(("Location", "/step/5"))
        .finish()
}

// =============================================================================
// Step 5: Complete
// =============================================================================

#[derive(Template)]
#[template(path = "bootstrap/step5_complete.html")]
struct Step5Template {
    version: &'static str,
    domain: String,
    client_id: String,
    client_secret: String,
    error: Option<String>,
}

/// Handle GET /step/5 - Completion page
pub async fn step5(state: web::Data<SharedWizardState>) -> HttpResponse {
    let wizard = state.read().await;

    // Redirect back if step 4 not complete
    if !wizard.step4_complete() {
        return HttpResponse::SeeOther()
            .insert_header(("Location", "/step/4"))
            .finish();
    }

    let template = Step5Template {
        version: VERSION,
        domain: wizard.domain.clone().unwrap_or_default(),
        client_id: wizard.infisical_client_id.clone().unwrap_or_default(),
        client_secret: wizard.infisical_client_secret.clone().unwrap_or_default(),
        error: None,
    };
    match template.render() {
        Ok(body) => HttpResponse::Ok().content_type("text/html").body(body),
        Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
    }
}

#[derive(Deserialize)]
pub struct Step5Form {
    confirm_text: String,
    #[serde(default)]
    saved_credentials: Option<String>,
}

/// Handle POST /step/5 - Complete setup
pub async fn step5_submit(
    state: web::Data<SharedWizardState>,
    form: web::Form<Step5Form>,
) -> HttpResponse {
    let wizard = state.read().await;

    // Validate confirmation
    if form.confirm_text.trim() != "I HAVE SAVED THIS" {
        let template = Step5Template {
            version: VERSION,
            domain: wizard.domain.clone().unwrap_or_default(),
            client_id: wizard.infisical_client_id.clone().unwrap_or_default(),
            client_secret: wizard.infisical_client_secret.clone().unwrap_or_default(),
            error: Some("Please type 'I HAVE SAVED THIS' exactly.".to_string()),
        };
        return match template.render() {
            Ok(body) => HttpResponse::BadRequest().content_type("text/html").body(body),
            Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
        };
    }

    // Setup complete - in a real implementation, we'd signal the bootstrap process to exit
    // For now, just show a success message by redirecting to a thank you or the server

    HttpResponse::Ok()
        .content_type("text/html")
        .body(r#"
            <!DOCTYPE html>
            <html>
            <head>
                <title>ROCI Setup Complete</title>
                <style>
                    body { font-family: sans-serif; text-align: center; padding: 4rem; background: #111827; color: white; }
                    h1 { color: #22c55e; }
                    p { color: #9ca3af; }
                </style>
            </head>
            <body>
                <h1>Setup Complete!</h1>
                <p>ROCI is now running. You can close this window.</p>
                <p>The bootstrap process will exit shortly.</p>
            </body>
            </html>
        "#)
}

// =============================================================================
// Helper Functions
// =============================================================================

/// Generate a random TOTP secret (placeholder implementation)
fn generate_totp_secret() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    // Simple base32-like encoding for demo purposes
    format!("ROCI{:X}", timestamp % 0xFFFFFFFF)
}

/// Generate a placeholder QR code SVG
fn generate_placeholder_qr() -> String {
    // URL-encoded simple SVG placeholder
    "%3Csvg%20xmlns%3D%22http%3A%2F%2Fwww.w3.org%2F2000%2Fsvg%22%20viewBox%3D%220%200%20200%20200%22%3E%3Crect%20fill%3D%22white%22%20width%3D%22200%22%20height%3D%22200%22%2F%3E%3Ctext%20x%3D%22100%22%20y%3D%22100%22%20text-anchor%3D%22middle%22%20font-size%3D%2212%22%3EQR%20Code%3C%2Ftext%3E%3Ctext%20x%3D%22100%22%20y%3D%22120%22%20text-anchor%3D%22middle%22%20font-size%3D%2210%22%3E(placeholder)%3C%2Ftext%3E%3C%2Fsvg%3E".to_string()
}

/// Generate a client ID (placeholder implementation)
fn generate_client_id() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    format!("roci-client-{:x}", timestamp % 0xFFFFFFFFFFFF)
}

/// Generate a client secret (placeholder implementation)
fn generate_client_secret() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    format!("roci-secret-{:x}{:x}", timestamp % 0xFFFFFFFFFFFF, (timestamp >> 48) % 0xFFFFFFFF)
}
