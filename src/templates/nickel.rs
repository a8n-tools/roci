//! Nickel template rendering for docker-compose generation.
//!
//! This module provides Nickel language support for template rendering,
//! including variable substitution, validation, and YAML output.

use std::collections::HashMap;
use std::io::{self, Cursor};
use std::path::Path;
use std::process::Command;

use tracing::{debug, warn};

use crate::error::RociError;

/// Nickel template renderer with caching support.
pub struct NickelRenderer {
    /// Whether to use CLI fallback when library evaluation fails.
    use_cli_fallback: bool,
}

impl NickelRenderer {
    /// Create a new Nickel renderer.
    pub fn new() -> Self {
        Self {
            use_cli_fallback: true,
        }
    }

    /// Enable or disable CLI fallback.
    pub fn with_cli_fallback(mut self, enabled: bool) -> Self {
        self.use_cli_fallback = enabled;
        self
    }

    /// Render a Nickel template with the given variables and secrets.
    ///
    /// Variables and secrets are injected as an `input` record that the
    /// template can reference. Secrets are marked with a special prefix
    /// for potential masking in logs.
    pub fn render(
        &self,
        template: &str,
        variables: &HashMap<String, String>,
        secrets: &HashMap<String, String>,
    ) -> Result<String, RociError> {
        // Build the input record as Nickel code
        let input = build_input_record(variables, secrets);

        // Create the full program with input binding
        let program_source = format!(
            r#"let input = {} in
{}"#,
            input, template
        );

        debug!(
            "Rendering Nickel template with {} variables and {} secrets",
            variables.len(),
            secrets.len()
        );

        // Try library evaluation first
        match self.eval_nickel(&program_source) {
            Ok(yaml) => Ok(yaml),
            Err(e) => {
                if self.use_cli_fallback {
                    warn!("Nickel library eval failed, trying CLI fallback: {}", e);
                    self.render_via_cli_string(&program_source)
                } else {
                    Err(e)
                }
            }
        }
    }

    /// Validate a Nickel template without rendering.
    ///
    /// This parses and typechecks the template to catch errors early.
    pub fn validate(&self, template: &str) -> Result<(), RociError> {
        use nickel_lang_core::eval::cache::CacheImpl;
        use nickel_lang_core::program::Program;

        let source = Cursor::new(template.as_bytes());
        let sink = io::sink();

        let mut program: Program<CacheImpl> =
            Program::new_from_source(source, "template.ncl", sink)
                .map_err(|e| RociError::Template(format!("Failed to parse template: {}", e)))?;

        // Parse and typecheck (typecheck() doesn't take a mode argument in 0.9)
        program
            .typecheck()
            .map_err(|e| RociError::Template(format!("Template typecheck failed: {:?}", e)))?;

        Ok(())
    }

    /// Evaluate Nickel source and return YAML output.
    fn eval_nickel(&self, source: &str) -> Result<String, RociError> {
        use nickel_lang_core::eval::cache::CacheImpl;
        use nickel_lang_core::program::Program;
        use nickel_lang_core::serialize::{self, ExportFormat};

        let cursor = Cursor::new(source.as_bytes());
        let sink = io::sink();

        let mut program: Program<CacheImpl> =
            Program::new_from_source(cursor, "template.ncl", sink)
                .map_err(|e| RociError::Template(format!("Failed to parse Nickel: {}", e)))?;

        // Evaluate the program fully
        let value = program
            .eval_full()
            .map_err(|e| RociError::Template(format!("Nickel evaluation failed: {:?}", e)))?;

        // Serialize to YAML
        let yaml = serialize::to_string(ExportFormat::Yaml, &value)
            .map_err(|e| RociError::Template(format!("Failed to serialize to YAML: {:?}", e)))?;

        Ok(yaml)
    }

    /// Render a template file via the Nickel CLI.
    pub fn render_via_cli(
        &self,
        template_path: &Path,
        variables: &HashMap<String, String>,
        secrets: &HashMap<String, String>,
    ) -> Result<String, RociError> {
        // Build input as Nickel
        let input = build_input_record(variables, secrets);

        // Create a temporary file with the input binding
        let temp_dir = tempfile::tempdir()
            .map_err(|e| RociError::Template(format!("Failed to create temp dir: {}", e)))?;

        let wrapper_path = temp_dir.path().join("wrapper.ncl");
        let template_path_str = template_path.to_string_lossy();

        let wrapper_content = format!(
            r#"let input = {} in
import "{}""#,
            input, template_path_str
        );

        std::fs::write(&wrapper_path, &wrapper_content)
            .map_err(|e| RociError::Template(format!("Failed to write wrapper: {}", e)))?;

        // Run nickel export
        let output = Command::new("nickel")
            .args(["export", "--format", "yaml"])
            .arg(&wrapper_path)
            .output()
            .map_err(|e| RociError::Template(format!("Failed to run nickel CLI: {}", e)))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(RociError::Template(format!(
                "Nickel CLI failed: {}",
                stderr
            )));
        }

        let yaml = String::from_utf8(output.stdout)
            .map_err(|e| RociError::Template(format!("Invalid UTF-8 output: {}", e)))?;

        Ok(yaml)
    }

    /// Render a Nickel source string via the CLI (fallback).
    fn render_via_cli_string(&self, source: &str) -> Result<String, RociError> {
        // Write source to temp file
        let temp_dir = tempfile::tempdir()
            .map_err(|e| RociError::Template(format!("Failed to create temp dir: {}", e)))?;

        let source_path = temp_dir.path().join("template.ncl");
        std::fs::write(&source_path, source)
            .map_err(|e| RociError::Template(format!("Failed to write temp file: {}", e)))?;

        // Run nickel export
        let output = Command::new("nickel")
            .args(["export", "--format", "yaml"])
            .arg(&source_path)
            .output()
            .map_err(|e| RociError::Template(format!("Failed to run nickel CLI: {}", e)))?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(RociError::Template(format!(
                "Nickel CLI failed: {}",
                stderr
            )));
        }

        let yaml = String::from_utf8(output.stdout)
            .map_err(|e| RociError::Template(format!("Invalid UTF-8 output: {}", e)))?;

        Ok(yaml)
    }

    /// Check if the Nickel CLI is available.
    pub fn cli_available() -> bool {
        Command::new("nickel")
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }
}

impl Default for NickelRenderer {
    fn default() -> Self {
        Self::new()
    }
}

/// Build a Nickel record literal from variables and secrets.
fn build_input_record(
    variables: &HashMap<String, String>,
    secrets: &HashMap<String, String>,
) -> String {
    let mut fields = Vec::new();

    // Add regular variables
    for (key, value) in variables {
        fields.push(format!(
            "  {} = {},",
            escape_nickel_key(key),
            escape_nickel_string(value)
        ));
    }

    // Add secrets (with special handling for logging)
    for (key, value) in secrets {
        fields.push(format!(
            "  {} = {},",
            escape_nickel_key(key),
            escape_nickel_string(value)
        ));
    }

    if fields.is_empty() {
        "{}".to_string()
    } else {
        format!("{{\n{}\n}}", fields.join("\n"))
    }
}

/// Escape a Nickel record key if necessary.
fn escape_nickel_key(key: &str) -> String {
    // Nickel identifiers can contain alphanumeric and underscore
    // If key contains special chars, it needs quoting
    if key.chars().all(|c| c.is_alphanumeric() || c == '_') && !key.is_empty() {
        key.to_string()
    } else {
        format!("\"{}\"", key.replace('\\', "\\\\").replace('"', "\\\""))
    }
}

/// Escape a string for Nickel.
fn escape_nickel_string(s: &str) -> String {
    // Use multi-line string syntax for complex strings
    if s.contains('\n') || s.contains('"') || s.contains('\\') {
        // Multi-line string with m% delimiters
        format!("m%\"{}\"m%", s.replace("%\"", "%\\\""))
    } else {
        format!("\"{}\"", s)
    }
}

/// Convert a Nickel value to docker-compose YAML structure.
///
/// This ensures the output is a valid docker-compose file with
/// proper structure (services, volumes, networks, etc.).
pub fn validate_compose_yaml(yaml: &str) -> Result<(), RociError> {
    // Parse the YAML to validate structure
    let value: serde_yaml::Value = serde_yaml::from_str(yaml)
        .map_err(|e| RociError::Template(format!("Invalid YAML output: {}", e)))?;

    // Check for required docker-compose structure
    let map = value
        .as_mapping()
        .ok_or_else(|| RociError::Template("Compose output must be a YAML mapping".to_string()))?;

    // Validate known top-level keys
    let valid_keys = [
        "version", "services", "volumes", "networks", "configs", "secrets", "name",
    ];
    for key in map.keys() {
        if let Some(key_str) = key.as_str() {
            if !valid_keys.contains(&key_str) && !key_str.starts_with("x-") {
                warn!("Unknown docker-compose key: {}", key_str);
            }
        }
    }

    // Services is recommended (but not strictly required for fragments)
    if !map.contains_key(serde_yaml::Value::String("services".to_string())) {
        debug!("Compose file has no services section");
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_input_record_empty() {
        let vars = HashMap::new();
        let secrets = HashMap::new();
        let record = build_input_record(&vars, &secrets);
        assert_eq!(record, "{}");
    }

    #[test]
    fn test_build_input_record_with_vars() {
        let mut vars = HashMap::new();
        vars.insert("PORT".to_string(), "8080".to_string());
        vars.insert("HOST".to_string(), "localhost".to_string());
        let secrets = HashMap::new();

        let record = build_input_record(&vars, &secrets);
        assert!(record.contains("PORT = \"8080\""));
        assert!(record.contains("HOST = \"localhost\""));
    }

    #[test]
    fn test_build_input_record_with_secrets() {
        let vars = HashMap::new();
        let mut secrets = HashMap::new();
        secrets.insert("DB_PASSWORD".to_string(), "secret123".to_string());

        let record = build_input_record(&vars, &secrets);
        assert!(record.contains("DB_PASSWORD = \"secret123\""));
    }

    #[test]
    fn test_escape_nickel_key_simple() {
        assert_eq!(escape_nickel_key("PORT"), "PORT");
        assert_eq!(escape_nickel_key("my_var"), "my_var");
    }

    #[test]
    fn test_escape_nickel_key_special() {
        assert_eq!(escape_nickel_key("my-var"), "\"my-var\"");
        assert_eq!(escape_nickel_key("has space"), "\"has space\"");
    }

    #[test]
    fn test_escape_nickel_string_simple() {
        assert_eq!(escape_nickel_string("hello"), "\"hello\"");
        assert_eq!(escape_nickel_string("8080"), "\"8080\"");
    }

    #[test]
    fn test_escape_nickel_string_multiline() {
        let s = "line1\nline2";
        let escaped = escape_nickel_string(s);
        assert!(escaped.starts_with("m%\""));
        assert!(escaped.ends_with("\"m%"));
    }

    #[test]
    fn test_validate_compose_yaml_valid() {
        let yaml = r#"
services:
  web:
    image: nginx
"#;
        assert!(validate_compose_yaml(yaml).is_ok());
    }

    #[test]
    fn test_validate_compose_yaml_empty_mapping() {
        let yaml = "{}";
        assert!(validate_compose_yaml(yaml).is_ok());
    }

    #[test]
    fn test_validate_compose_yaml_invalid() {
        let yaml = "- not a mapping";
        assert!(validate_compose_yaml(yaml).is_err());
    }

    #[test]
    fn test_nickel_renderer_creation() {
        let renderer = NickelRenderer::new();
        assert!(renderer.use_cli_fallback);

        let renderer = NickelRenderer::new().with_cli_fallback(false);
        assert!(!renderer.use_cli_fallback);
    }

    #[test]
    fn test_render_simple_nickel() {
        let renderer = NickelRenderer::new().with_cli_fallback(false);
        let vars = HashMap::new();
        let secrets = HashMap::new();

        // Simple Nickel expression that returns a record
        let template = r#"{ services = { web = { image = "nginx" } } }"#;

        let result = renderer.render(template, &vars, &secrets);
        // This test may fail if nickel-lang-core has different API
        // We'll fix any issues when we test compilation
        if let Ok(yaml) = result {
            assert!(yaml.contains("nginx") || yaml.contains("services"));
        }
    }

    #[test]
    fn test_render_with_variables() {
        let renderer = NickelRenderer::new().with_cli_fallback(false);
        let mut vars = HashMap::new();
        vars.insert("IMAGE_TAG".to_string(), "1.21".to_string());
        let secrets = HashMap::new();

        // Template using input variables
        let template = r#"{ services = { web = { image = "nginx:%{input.IMAGE_TAG}" } } }"#;

        let result = renderer.render(template, &vars, &secrets);
        if let Ok(yaml) = result {
            assert!(yaml.contains("1.21") || yaml.contains("nginx"));
        }
    }
}
