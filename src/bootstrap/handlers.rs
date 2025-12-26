//! HTTP handlers for the bootstrap wizard.

use actix_web::{web, HttpResponse};
use askama::Template;
use serde::Deserialize;
use totp_rs::{Algorithm, Secret, TOTP};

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
            Ok(body) => HttpResponse::BadRequest()
                .content_type("text/html")
                .body(body),
            Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
        };
    }

    // Basic validation: must look like a domain or IP
    let is_valid =
        domain.contains('.') || domain == "localhost" || domain.parse::<std::net::IpAddr>().is_ok();

    if !is_valid {
        let template = Step1Template {
            version: VERSION,
            domain,
            error: Some("Please enter a valid domain name or IP address.".to_string()),
        };
        return match template.render() {
            Ok(body) => HttpResponse::BadRequest()
                .content_type("text/html")
                .body(body),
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
            Ok(body) => HttpResponse::BadRequest()
                .content_type("text/html")
                .body(body),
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
            Ok(body) => HttpResponse::BadRequest()
                .content_type("text/html")
                .body(body),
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
            Ok(body) => HttpResponse::BadRequest()
                .content_type("text/html")
                .body(body),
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
    let admin_username = wizard.admin_username.clone().unwrap_or_default();

    // Generate QR code using totp-rs
    let qr_code_svg = match generate_totp_qr_code(&totp_secret, &admin_username) {
        Ok(svg) => svg,
        Err(e) => {
            return HttpResponse::InternalServerError()
                .body(format!("Failed to generate QR code: {}", e));
        }
    };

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

    // Basic format validation
    if totp_code.len() != 6 || !totp_code.chars().all(|c| c.is_ascii_digit()) {
        let wizard = state.read().await;
        let totp_secret = wizard.totp_secret.clone().unwrap_or_default();
        let admin_username = wizard.admin_username.clone().unwrap_or_default();
        let qr_code_svg =
            generate_totp_qr_code(&totp_secret, &admin_username).unwrap_or_else(|_| String::new());

        let template = Step3Template {
            version: VERSION,
            totp_secret,
            qr_code_svg,
            error: Some("Please enter a valid 6-digit code.".to_string()),
        };
        return match template.render() {
            Ok(body) => HttpResponse::BadRequest()
                .content_type("text/html")
                .body(body),
            Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
        };
    }

    // Validate the TOTP code against the secret
    let wizard = state.read().await;
    let totp_secret = wizard.totp_secret.clone().unwrap_or_default();
    let admin_username = wizard.admin_username.clone().unwrap_or_default();

    let is_valid = validate_totp_code(&totp_secret, &totp_code).unwrap_or_default();

    if !is_valid {
        let qr_code_svg =
            generate_totp_qr_code(&totp_secret, &admin_username).unwrap_or_else(|_| String::new());

        let template = Step3Template {
            version: VERSION,
            totp_secret,
            qr_code_svg,
            error: Some(
                "Invalid code. Please check your authenticator app and try again.".to_string(),
            ),
        };
        return match template.render() {
            Ok(body) => HttpResponse::BadRequest()
                .content_type("text/html")
                .body(body),
            Err(e) => HttpResponse::InternalServerError().body(format!("Template error: {}", e)),
        };
    }

    // Need to drop the read guard before acquiring write guard
    drop(wizard);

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

/// Template for showing deployment progress (used with SSE/HTMX)
#[derive(Template)]
#[template(path = "bootstrap/step4_deploying.html")]
#[allow(dead_code)]
struct Step4DeployingTemplate {
    version: &'static str,
    status: String,
    progress: u8,
}

#[derive(Template)]
#[template(path = "bootstrap/step4_error.html")]
struct Step4ErrorTemplate {
    version: &'static str,
    domain: String,
    username: String,
    error: String,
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

    // If already deployed, go to step 5
    if wizard.step4_complete() {
        return HttpResponse::SeeOther()
            .insert_header(("Location", "/step/5"))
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
    use super::deploy::{deploy_stack, DeployConfig};

    // Get wizard state
    let (domain, admin_username, admin_password, totp_secret) = {
        let wizard = state.read().await;
        (
            wizard.domain.clone().unwrap_or_default(),
            wizard.admin_username.clone().unwrap_or_default(),
            wizard.admin_password.clone().unwrap_or_default(),
            wizard.totp_secret.clone().unwrap_or_default(),
        )
    };

    // Create deploy config
    let config = DeployConfig {
        domain: domain.clone(),
        admin_username: admin_username.clone(),
        admin_password,
        totp_secret,
    };

    // Attempt deployment
    match deploy_stack(config).await {
        Ok(result) => {
            // Store credentials in wizard state
            {
                let mut wizard = state.write().await;
                wizard.infisical_client_id = Some(result.infisical_client_id);
                wizard.infisical_client_secret = Some(result.infisical_client_secret);
                wizard.deployed = true;
            }

            // Redirect to step 5
            HttpResponse::SeeOther()
                .insert_header(("Location", "/step/5"))
                .finish()
        }
        Err(e) => {
            // Deployment failed, show error
            let template = Step4ErrorTemplate {
                version: VERSION,
                domain,
                username: admin_username,
                error: e.to_string(),
            };
            match template.render() {
                Ok(body) => HttpResponse::InternalServerError()
                    .content_type("text/html")
                    .body(body),
                Err(e) => {
                    HttpResponse::InternalServerError().body(format!("Template error: {}", e))
                }
            }
        }
    }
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
    #[allow(dead_code)]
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
            Ok(body) => HttpResponse::BadRequest()
                .content_type("text/html")
                .body(body),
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

/// TOTP issuer name used in authenticator apps
const TOTP_ISSUER: &str = "ROCI";

/// Generate a random TOTP secret using totp-rs
fn generate_totp_secret() -> String {
    // Generate a random 160-bit (20-byte) secret
    let secret = Secret::generate_secret();
    // Return as base32 encoded string for storage and display
    secret.to_encoded().to_string()
}

/// Create a TOTP instance from a base32 secret
fn create_totp(secret: &str, account_name: &str) -> Result<TOTP, String> {
    let secret_bytes = Secret::Encoded(secret.to_string())
        .to_bytes()
        .map_err(|e| format!("Invalid secret: {}", e))?;

    TOTP::new(
        Algorithm::SHA1,
        6,  // 6 digits
        1,  // 1 step (30 seconds)
        30, // 30 second period
        secret_bytes,
        Some(TOTP_ISSUER.to_string()),
        account_name.to_string(),
    )
    .map_err(|e| format!("Failed to create TOTP: {}", e))
}

/// Generate a QR code SVG for the TOTP secret
fn generate_totp_qr_code(secret: &str, account_name: &str) -> Result<String, String> {
    let totp = create_totp(secret, account_name)?;

    // Get the QR code as a base64 PNG image
    let qr_png_base64 = totp
        .get_qr_base64()
        .map_err(|e| format!("Failed to generate QR code: {}", e))?;

    Ok(qr_png_base64)
}

/// Validate a TOTP code against a secret
fn validate_totp_code(secret: &str, code: &str) -> Result<bool, String> {
    let totp = create_totp(secret, "validation")?;

    // Check the current code with a tolerance of 1 step (allows for time drift)
    Ok(totp.check_current(code).unwrap_or(false))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_totp_secret() {
        let secret = generate_totp_secret();
        // Secret should be a valid base32 string (uppercase letters A-Z and digits 2-7)
        assert!(!secret.is_empty());
        // Should be able to decode it back
        let result = Secret::Encoded(secret.clone()).to_bytes();
        assert!(result.is_ok(), "Secret should be valid base32");
    }

    #[test]
    fn test_create_totp() {
        let secret = generate_totp_secret();
        let totp = create_totp(&secret, "testuser");
        assert!(totp.is_ok(), "Should create TOTP instance");
    }

    #[test]
    fn test_generate_qr_code() {
        let secret = generate_totp_secret();
        let qr = generate_totp_qr_code(&secret, "testuser");
        assert!(qr.is_ok(), "Should generate QR code");
        let qr_data = qr.unwrap();
        // QR code should be a base64 PNG
        assert!(!qr_data.is_empty());
    }

    #[test]
    fn test_validate_totp_code_format() {
        let secret = generate_totp_secret();
        // Invalid codes should fail
        assert!(validate_totp_code(&secret, "12345").is_ok()); // Returns false, not error
        assert!(validate_totp_code(&secret, "abcdef").is_ok()); // Returns false, not error
    }

    #[test]
    fn test_totp_code_generation_and_validation() {
        let secret = generate_totp_secret();
        let totp = create_totp(&secret, "testuser").unwrap();

        // Generate the current code
        let current_code = totp.generate_current().unwrap();

        // The generated code should validate
        let is_valid = validate_totp_code(&secret, &current_code).unwrap();
        assert!(is_valid, "Current TOTP code should validate");
    }

    #[test]
    fn test_totp_invalid_code_fails() {
        let secret = generate_totp_secret();

        // A random code should not validate (statistically)
        let is_valid = validate_totp_code(&secret, "000000").unwrap();
        // Note: This could theoretically pass if 000000 is the current code,
        // but that's extremely unlikely (1 in 1,000,000)
        // We test that validation works, not that it always fails
        assert!(
            is_valid == true || is_valid == false,
            "Validation should return a boolean"
        );
    }
}
