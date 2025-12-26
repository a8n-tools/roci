//! Template parsing and variable extraction.
//!
//! Parses template files to extract configuration variables and metadata.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use regex::Regex;
use serde::{Deserialize, Serialize};
use tracing::{debug, warn};

use crate::error::RociError;

/// Represents a variable in a template that needs user input.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TemplateVariable {
    /// Variable name (e.g., "POSTGRES_PASSWORD").
    pub name: String,
    /// Human-readable label.
    pub label: Option<String>,
    /// Description of what this variable is for.
    pub description: Option<String>,
    /// Default value if any.
    pub default: Option<String>,
    /// Whether this variable is required.
    pub required: bool,
    /// Whether this is a secret/password (should be masked).
    pub secret: bool,
    /// Type hint (string, number, boolean, etc.).
    pub var_type: VariableType,
    /// Validation pattern (regex).
    pub pattern: Option<String>,
    /// Enum of valid values.
    pub choices: Option<Vec<String>>,
}

/// Type of a template variable.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum VariableType {
    #[default]
    String,
    Number,
    Boolean,
    Port,
    Path,
    Email,
    Url,
    Password,
}

/// Parsed template configuration.
#[derive(Debug, Clone)]
pub struct TemplateConfig {
    /// Template name.
    pub name: String,
    /// Template version.
    pub version: String,
    /// Human-readable title.
    pub title: Option<String>,
    /// Template description.
    pub description: Option<String>,
    /// Variables that need to be configured.
    pub variables: Vec<TemplateVariable>,
    /// The raw template content.
    pub raw_content: String,
    /// Labels/tags for categorization.
    pub labels: Vec<String>,
    /// Minimum ROCI version required.
    pub min_roci_version: Option<String>,
}

/// Parser for template files.
pub struct TemplateParser {
    /// Regex for finding ${VAR} style placeholders.
    var_pattern: Regex,
    /// Regex for finding ${VAR:-default} style placeholders.
    var_with_default_pattern: Regex,
}

impl TemplateParser {
    /// Create a new template parser.
    pub fn new() -> Self {
        Self {
            var_pattern: Regex::new(r"\$\{([A-Z_][A-Z0-9_]*)\}").expect("Invalid regex"),
            var_with_default_pattern: Regex::new(r"\$\{([A-Z_][A-Z0-9_]*):-([^}]*)\}")
                .expect("Invalid regex"),
        }
    }

    /// Parse a template file and extract configuration.
    pub fn parse(
        &self,
        content: &str,
        name: &str,
        version: &str,
    ) -> Result<TemplateConfig, RociError> {
        let mut variables = Vec::new();
        let mut seen_vars = std::collections::HashSet::new();

        // Extract variables with defaults first
        for cap in self.var_with_default_pattern.captures_iter(content) {
            let var_name = &cap[1];
            let default_value = &cap[2];

            if seen_vars.insert(var_name.to_string()) {
                variables.push(self.create_variable(var_name, Some(default_value)));
            }
        }

        // Extract variables without defaults
        for cap in self.var_pattern.captures_iter(content) {
            let var_name = &cap[1];

            // Skip if already found with default
            if seen_vars.insert(var_name.to_string()) {
                variables.push(self.create_variable(var_name, None));
            }
        }

        // Sort variables by name for consistent ordering
        variables.sort_by(|a, b| a.name.cmp(&b.name));

        debug!(
            "Parsed template {} v{}: {} variables",
            name,
            version,
            variables.len()
        );

        Ok(TemplateConfig {
            name: name.to_string(),
            version: version.to_string(),
            title: None,
            description: None,
            variables,
            raw_content: content.to_string(),
            labels: Vec::new(),
            min_roci_version: None,
        })
    }

    /// Parse a template with additional metadata from a metadata file.
    pub fn parse_with_metadata(
        &self,
        content: &str,
        metadata_path: &Path,
        name: &str,
        version: &str,
    ) -> Result<TemplateConfig, RociError> {
        let mut config = self.parse(content, name, version)?;

        if metadata_path.exists() {
            let metadata_content = fs::read_to_string(metadata_path).map_err(|e| {
                RociError::Template(format!(
                    "Failed to read metadata file {:?}: {}",
                    metadata_path, e
                ))
            })?;

            self.apply_metadata(&mut config, &metadata_content)?;
        }

        Ok(config)
    }

    /// Apply metadata from a metadata.yml file to the config.
    fn apply_metadata(&self, config: &mut TemplateConfig, metadata: &str) -> Result<(), RociError> {
        let meta: serde_yaml::Value = serde_yaml::from_str(metadata)
            .map_err(|e| RociError::Template(format!("Failed to parse metadata YAML: {}", e)))?;

        // Extract top-level metadata
        if let Some(title) = meta.get("title").and_then(|v| v.as_str()) {
            config.title = Some(title.to_string());
        }

        if let Some(desc) = meta.get("description").and_then(|v| v.as_str()) {
            config.description = Some(desc.to_string());
        }

        if let Some(labels) = meta.get("labels").and_then(|v| v.as_sequence()) {
            config.labels = labels
                .iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect();
        }

        if let Some(min_version) = meta.get("min_roci_version").and_then(|v| v.as_str()) {
            config.min_roci_version = Some(min_version.to_string());
        }

        // Apply variable metadata
        if let Some(vars) = meta.get("variables").and_then(|v| v.as_mapping()) {
            for (var_name, var_meta) in vars {
                let var_name = var_name.as_str().unwrap_or_default();

                if let Some(var) = config.variables.iter_mut().find(|v| v.name == var_name) {
                    self.apply_variable_metadata(var, var_meta);
                }
            }
        }

        Ok(())
    }

    /// Apply metadata to a specific variable.
    fn apply_variable_metadata(&self, var: &mut TemplateVariable, meta: &serde_yaml::Value) {
        if let Some(label) = meta.get("label").and_then(|v| v.as_str()) {
            var.label = Some(label.to_string());
        }

        if let Some(desc) = meta.get("description").and_then(|v| v.as_str()) {
            var.description = Some(desc.to_string());
        }

        if let Some(default) = meta.get("default").and_then(|v| v.as_str()) {
            var.default = Some(default.to_string());
        }

        if let Some(required) = meta.get("required").and_then(|v| v.as_bool()) {
            var.required = required;
        }

        if let Some(secret) = meta.get("secret").and_then(|v| v.as_bool()) {
            var.secret = secret;
        }

        if let Some(var_type) = meta.get("type").and_then(|v| v.as_str()) {
            var.var_type = match var_type.to_lowercase().as_str() {
                "number" | "integer" | "int" => VariableType::Number,
                "boolean" | "bool" => VariableType::Boolean,
                "port" => VariableType::Port,
                "path" => VariableType::Path,
                "email" => VariableType::Email,
                "url" => VariableType::Url,
                "password" | "secret" => VariableType::Password,
                _ => VariableType::String,
            };
        }

        if let Some(pattern) = meta.get("pattern").and_then(|v| v.as_str()) {
            var.pattern = Some(pattern.to_string());
        }

        if let Some(choices) = meta.get("choices").and_then(|v| v.as_sequence()) {
            var.choices = Some(
                choices
                    .iter()
                    .filter_map(|v| v.as_str().map(String::from))
                    .collect(),
            );
        }
    }

    /// Create a variable from a name and optional default.
    fn create_variable(&self, name: &str, default: Option<&str>) -> TemplateVariable {
        // Infer type and secret status from common naming patterns
        let name_lower = name.to_lowercase();
        let (var_type, secret) = if name_lower.contains("password") || name_lower.contains("secret")
        {
            (VariableType::Password, true)
        } else if name_lower.contains("port") {
            (VariableType::Port, false)
        } else if name_lower.contains("email") {
            (VariableType::Email, false)
        } else if name_lower.contains("url") || name_lower.contains("uri") {
            (VariableType::Url, false)
        } else if name_lower.contains("path") || name_lower.contains("dir") {
            (VariableType::Path, false)
        } else {
            (VariableType::String, false)
        };

        // Generate a human-readable label
        let label = name
            .replace('_', " ")
            .split_whitespace()
            .map(|word| {
                let mut chars = word.chars();
                match chars.next() {
                    None => String::new(),
                    Some(first) => {
                        first.to_uppercase().collect::<String>()
                            + chars.as_str().to_lowercase().as_str()
                    }
                }
            })
            .collect::<Vec<_>>()
            .join(" ");

        TemplateVariable {
            name: name.to_string(),
            label: Some(label),
            description: None,
            default: default.map(String::from),
            required: default.is_none(),
            secret,
            var_type,
            pattern: None,
            choices: None,
        }
    }

    /// Render a template with the provided variables.
    pub fn render(
        &self,
        template: &str,
        variables: &HashMap<String, String>,
    ) -> Result<String, RociError> {
        let mut result = template.to_string();

        // Replace variables with defaults first
        result = self
            .var_with_default_pattern
            .replace_all(&result, |caps: &regex::Captures| {
                let var_name = &caps[1];
                let default = &caps[2];
                variables
                    .get(var_name)
                    .cloned()
                    .unwrap_or_else(|| default.to_string())
            })
            .to_string();

        // Replace simple variables
        result = self
            .var_pattern
            .replace_all(&result, |caps: &regex::Captures| {
                let var_name = &caps[1];
                variables.get(var_name).cloned().unwrap_or_else(|| {
                    warn!("Variable {} not provided and has no default", var_name);
                    format!("${{{}}}", var_name)
                })
            })
            .to_string();

        Ok(result)
    }

    /// Validate that all required variables are provided.
    pub fn validate_variables(
        &self,
        config: &TemplateConfig,
        provided: &HashMap<String, String>,
    ) -> Result<(), RociError> {
        let mut missing = Vec::new();

        for var in &config.variables {
            if var.required && !provided.contains_key(&var.name) && var.default.is_none() {
                missing.push(var.name.clone());
            }
        }

        if !missing.is_empty() {
            return Err(RociError::Template(format!(
                "Missing required variables: {}",
                missing.join(", ")
            )));
        }

        Ok(())
    }
}

impl Default for TemplateParser {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_simple_variables() {
        let parser = TemplateParser::new();
        let template = r#"
services:
  db:
    image: postgres:${POSTGRES_VERSION}
    environment:
      POSTGRES_USER: ${POSTGRES_USER}
      POSTGRES_PASSWORD: ${POSTGRES_PASSWORD}
"#;

        let config = parser.parse(template, "postgres", "1.0").unwrap();

        assert_eq!(config.variables.len(), 3);
        assert!(config
            .variables
            .iter()
            .any(|v| v.name == "POSTGRES_VERSION"));
        assert!(config.variables.iter().any(|v| v.name == "POSTGRES_USER"));
        assert!(config
            .variables
            .iter()
            .any(|v| v.name == "POSTGRES_PASSWORD"));

        // Check that password is marked as secret
        let password_var = config
            .variables
            .iter()
            .find(|v| v.name == "POSTGRES_PASSWORD")
            .unwrap();
        assert!(password_var.secret);
        assert_eq!(password_var.var_type, VariableType::Password);
    }

    #[test]
    fn test_parse_variables_with_defaults() {
        let parser = TemplateParser::new();
        let template = r#"
services:
  web:
    image: nginx:${NGINX_VERSION:-latest}
    ports:
      - "${HTTP_PORT:-80}:80"
"#;

        let config = parser.parse(template, "nginx", "1.0").unwrap();

        assert_eq!(config.variables.len(), 2);

        let nginx_version = config
            .variables
            .iter()
            .find(|v| v.name == "NGINX_VERSION")
            .unwrap();
        assert_eq!(nginx_version.default, Some("latest".to_string()));
        assert!(!nginx_version.required);

        let http_port = config
            .variables
            .iter()
            .find(|v| v.name == "HTTP_PORT")
            .unwrap();
        assert_eq!(http_port.default, Some("80".to_string()));
        assert_eq!(http_port.var_type, VariableType::Port);
    }

    #[test]
    fn test_render_template() {
        let parser = TemplateParser::new();
        let template = r#"
services:
  db:
    image: postgres:${POSTGRES_VERSION:-15}
    environment:
      POSTGRES_USER: ${POSTGRES_USER}
"#;

        let mut vars = HashMap::new();
        vars.insert("POSTGRES_USER".to_string(), "admin".to_string());

        let rendered = parser.render(template, &vars).unwrap();

        assert!(rendered.contains("postgres:15")); // Default used
        assert!(rendered.contains("POSTGRES_USER: admin")); // Provided value used
    }

    #[test]
    fn test_variable_label_generation() {
        let parser = TemplateParser::new();
        let template = "${POSTGRES_DB_NAME}";

        let config = parser.parse(template, "test", "1.0").unwrap();
        let var = &config.variables[0];

        assert_eq!(var.label, Some("Postgres Db Name".to_string()));
    }

    #[test]
    fn test_validate_variables() {
        let parser = TemplateParser::new();
        let template = "${REQUIRED_VAR} ${OPTIONAL_VAR:-default}";

        let config = parser.parse(template, "test", "1.0").unwrap();

        // Missing required variable
        let vars = HashMap::new();
        let result = parser.validate_variables(&config, &vars);
        assert!(result.is_err());

        // With required variable
        let mut vars = HashMap::new();
        vars.insert("REQUIRED_VAR".to_string(), "value".to_string());
        let result = parser.validate_variables(&config, &vars);
        assert!(result.is_ok());
    }

    #[test]
    fn test_variable_type_inference() {
        let parser = TemplateParser::new();
        let template = r#"
${DB_PASSWORD}
${HTTP_PORT}
${ADMIN_EMAIL}
${BASE_URL}
${DATA_PATH}
"#;

        let config = parser.parse(template, "test", "1.0").unwrap();

        let password = config
            .variables
            .iter()
            .find(|v| v.name == "DB_PASSWORD")
            .unwrap();
        assert_eq!(password.var_type, VariableType::Password);
        assert!(password.secret);

        let port = config
            .variables
            .iter()
            .find(|v| v.name == "HTTP_PORT")
            .unwrap();
        assert_eq!(port.var_type, VariableType::Port);

        let email = config
            .variables
            .iter()
            .find(|v| v.name == "ADMIN_EMAIL")
            .unwrap();
        assert_eq!(email.var_type, VariableType::Email);

        let url = config
            .variables
            .iter()
            .find(|v| v.name == "BASE_URL")
            .unwrap();
        assert_eq!(url.var_type, VariableType::Url);

        let path = config
            .variables
            .iter()
            .find(|v| v.name == "DATA_PATH")
            .unwrap();
        assert_eq!(path.var_type, VariableType::Path);
    }
}
