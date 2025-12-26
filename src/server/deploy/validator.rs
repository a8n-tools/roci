//! Docker Compose validation for ROCI deployments.
//!
//! This module validates rendered compose.yml files to ensure they are
//! safe and valid before deployment.

use std::collections::HashSet;

use serde_yaml::Value;
use tracing::warn;

use crate::error::RociError;

/// Paths that are never allowed in volume mounts.
const DENIED_VOLUME_PATHS: &[&str] = &[
    "/",
    "/bin",
    "/boot",
    "/dev",
    "/etc",
    "/lib",
    "/lib32",
    "/lib64",
    "/libx32",
    "/proc",
    "/root",
    "/run",
    "/sbin",
    "/sys",
    "/usr",
    "/var/run",
    "/var/lock",
];

/// Valid top-level keys in a docker-compose file.
const VALID_TOP_LEVEL_KEYS: &[&str] = &[
    "version",
    "name",
    "services",
    "volumes",
    "networks",
    "configs",
    "secrets",
];

/// Validate a rendered compose.yml file.
///
/// This function performs the following validations:
/// 1. Parses the YAML to ensure it's valid
/// 2. Validates the structure matches docker-compose format
/// 3. Checks for required fields (services)
/// 4. Validates volume paths for security
/// 5. Checks for common configuration issues
///
/// # Errors
///
/// Returns an error if:
/// - The YAML is invalid
/// - The structure doesn't match docker-compose format
/// - Volume paths include sensitive system directories
/// - Other validation rules are violated
pub fn validate_compose(compose_yml: &str) -> Result<(), RociError> {
    // Parse the YAML
    let value: Value = serde_yaml::from_str(compose_yml)
        .map_err(|e| RociError::Validation(format!("Invalid YAML: {}", e)))?;

    // Must be a mapping
    let root = value.as_mapping().ok_or_else(|| {
        RociError::Validation("Compose file must be a YAML mapping".to_string())
    })?;

    // Validate top-level keys
    validate_top_level_keys(root)?;

    // Validate services section
    if let Some(services) = root.get(&Value::String("services".to_string())) {
        validate_services(services)?;
    } else {
        // Services is required for deployment
        return Err(RociError::Validation(
            "Compose file must have a 'services' section".to_string(),
        ));
    }

    // Validate volumes section if present
    if let Some(volumes) = root.get(&Value::String("volumes".to_string())) {
        validate_volumes_section(volumes)?;
    }

    // Validate networks section if present
    if let Some(networks) = root.get(&Value::String("networks".to_string())) {
        validate_networks_section(networks)?;
    }

    Ok(())
}

/// Validate top-level keys in the compose file.
fn validate_top_level_keys(root: &serde_yaml::Mapping) -> Result<(), RociError> {
    let valid_keys: HashSet<&str> = VALID_TOP_LEVEL_KEYS.iter().copied().collect();

    for key in root.keys() {
        if let Some(key_str) = key.as_str() {
            // Allow extension fields (x-*)
            if key_str.starts_with("x-") {
                continue;
            }

            if !valid_keys.contains(key_str) {
                warn!("Unknown top-level key in compose file: {}", key_str);
            }
        }
    }

    Ok(())
}

/// Validate the services section.
fn validate_services(services: &Value) -> Result<(), RociError> {
    let services_map = services.as_mapping().ok_or_else(|| {
        RociError::Validation("'services' must be a mapping".to_string())
    })?;

    if services_map.is_empty() {
        return Err(RociError::Validation(
            "'services' section must not be empty".to_string(),
        ));
    }

    for (service_name, service_def) in services_map {
        let name = service_name
            .as_str()
            .unwrap_or("<unknown>");

        validate_service(name, service_def)?;
    }

    Ok(())
}

/// Validate a single service definition.
fn validate_service(name: &str, service: &Value) -> Result<(), RociError> {
    let service_map = service.as_mapping().ok_or_else(|| {
        RociError::Validation(format!("Service '{}' must be a mapping", name))
    })?;

    // Check for image or build (at least one is required)
    let has_image = service_map.contains_key(&Value::String("image".to_string()));
    let has_build = service_map.contains_key(&Value::String("build".to_string()));

    if !has_image && !has_build {
        return Err(RociError::Validation(format!(
            "Service '{}' must have either 'image' or 'build'",
            name
        )));
    }

    // Validate volumes if present
    if let Some(volumes) = service_map.get(&Value::String("volumes".to_string())) {
        validate_service_volumes(name, volumes)?;
    }

    // Validate ports if present
    if let Some(ports) = service_map.get(&Value::String("ports".to_string())) {
        validate_service_ports(name, ports)?;
    }

    // Check for privileged mode
    if let Some(privileged) = service_map.get(&Value::String("privileged".to_string())) {
        if privileged.as_bool() == Some(true) {
            warn!("Service '{}' has privileged mode enabled", name);
        }
    }

    // Check for network_mode: host
    if let Some(network_mode) = service_map.get(&Value::String("network_mode".to_string())) {
        if network_mode.as_str() == Some("host") {
            warn!("Service '{}' uses host network mode", name);
        }
    }

    Ok(())
}

/// Validate service volume mounts.
fn validate_service_volumes(service_name: &str, volumes: &Value) -> Result<(), RociError> {
    let volumes_list = match volumes {
        Value::Sequence(seq) => seq,
        _ => {
            return Err(RociError::Validation(format!(
                "Service '{}' volumes must be a list",
                service_name
            )));
        }
    };

    for volume in volumes_list {
        match volume {
            // Short syntax: "/host/path:/container/path"
            Value::String(vol_str) => {
                validate_volume_string(service_name, vol_str)?;
            }
            // Long syntax: { type: bind, source: /host, target: /container }
            Value::Mapping(vol_map) => {
                validate_volume_mapping(service_name, vol_map)?;
            }
            _ => {
                return Err(RociError::Validation(format!(
                    "Service '{}' has invalid volume definition",
                    service_name
                )));
            }
        }
    }

    Ok(())
}

/// Validate a short-syntax volume string.
fn validate_volume_string(service_name: &str, vol_str: &str) -> Result<(), RociError> {
    // Parse the volume string
    // Formats: "host:container", "host:container:mode", "volume_name:container"
    let parts: Vec<&str> = vol_str.split(':').collect();

    if parts.len() >= 2 {
        let host_path = parts[0];

        // Check if it's an absolute path (bind mount)
        if host_path.starts_with('/') {
            check_denied_path(service_name, host_path)?;
        }
    }

    Ok(())
}

/// Validate a long-syntax volume mapping.
fn validate_volume_mapping(
    service_name: &str,
    vol_map: &serde_yaml::Mapping,
) -> Result<(), RociError> {
    // Check for bind mount type
    let vol_type = vol_map
        .get(&Value::String("type".to_string()))
        .and_then(|v| v.as_str())
        .unwrap_or("volume");

    if vol_type == "bind" {
        // Check the source path
        if let Some(source) = vol_map
            .get(&Value::String("source".to_string()))
            .and_then(|v| v.as_str())
        {
            check_denied_path(service_name, source)?;
        }
    }

    Ok(())
}

/// Check if a path is in the denied list.
fn check_denied_path(service_name: &str, path: &str) -> Result<(), RociError> {
    for denied in DENIED_VOLUME_PATHS {
        if path == *denied {
            return Err(RociError::Validation(format!(
                "Service '{}' has volume mount to denied path: {}",
                service_name, path
            )));
        }

        // Check if path is under a denied directory
        let denied_prefix = format!("{}/", denied);
        if path.starts_with(&denied_prefix) {
            return Err(RociError::Validation(format!(
                "Service '{}' has volume mount under denied path: {}",
                service_name, path
            )));
        }
    }

    Ok(())
}

/// Validate service port mappings.
fn validate_service_ports(service_name: &str, ports: &Value) -> Result<(), RociError> {
    let ports_list = match ports {
        Value::Sequence(seq) => seq,
        _ => {
            return Err(RociError::Validation(format!(
                "Service '{}' ports must be a list",
                service_name
            )));
        }
    };

    for port in ports_list {
        match port {
            Value::String(port_str) => {
                validate_port_string(service_name, port_str)?;
            }
            Value::Number(num) => {
                // Just a port number, valid
                if let Some(n) = num.as_u64() {
                    if n > 65535 {
                        return Err(RociError::Validation(format!(
                            "Service '{}' has invalid port number: {}",
                            service_name, n
                        )));
                    }
                }
            }
            Value::Mapping(port_map) => {
                validate_port_mapping(service_name, port_map)?;
            }
            _ => {
                return Err(RociError::Validation(format!(
                    "Service '{}' has invalid port definition",
                    service_name
                )));
            }
        }
    }

    Ok(())
}

/// Validate a port string like "8080:80" or "127.0.0.1:8080:80".
fn validate_port_string(service_name: &str, port_str: &str) -> Result<(), RociError> {
    // Parse port string
    // Formats: "container", "host:container", "ip:host:container"
    let parts: Vec<&str> = port_str.split(':').collect();

    let port_part = parts.last().unwrap_or(&"");

    // Extract just the port number (might have /tcp or /udp suffix)
    let port_num_str = port_part.split('/').next().unwrap_or("");

    // Handle port ranges like "8000-8100"
    let port_num_str = port_num_str.split('-').next().unwrap_or("");

    if !port_num_str.is_empty() {
        let port: u32 = port_num_str.parse().map_err(|_| {
            RociError::Validation(format!(
                "Service '{}' has invalid port: {}",
                service_name, port_str
            ))
        })?;

        if port > 65535 {
            return Err(RociError::Validation(format!(
                "Service '{}' has invalid port number: {}",
                service_name, port
            )));
        }
    }

    Ok(())
}

/// Validate a long-syntax port mapping.
fn validate_port_mapping(
    service_name: &str,
    port_map: &serde_yaml::Mapping,
) -> Result<(), RociError> {
    // Check target port
    if let Some(target) = port_map.get(&Value::String("target".to_string())) {
        if let Some(n) = target.as_u64() {
            if n > 65535 {
                return Err(RociError::Validation(format!(
                    "Service '{}' has invalid target port: {}",
                    service_name, n
                )));
            }
        }
    }

    // Check published port
    if let Some(published) = port_map.get(&Value::String("published".to_string())) {
        if let Some(n) = published.as_u64() {
            if n > 65535 {
                return Err(RociError::Validation(format!(
                    "Service '{}' has invalid published port: {}",
                    service_name, n
                )));
            }
        }
    }

    Ok(())
}

/// Validate the top-level volumes section.
fn validate_volumes_section(volumes: &Value) -> Result<(), RociError> {
    let volumes_map = match volumes {
        Value::Mapping(m) => m,
        Value::Null => return Ok(()), // Empty volumes section is OK
        _ => {
            return Err(RociError::Validation(
                "'volumes' section must be a mapping".to_string(),
            ));
        }
    };

    for (vol_name, vol_def) in volumes_map {
        let name = vol_name.as_str().unwrap_or("<unknown>");

        // Check for external volumes
        if let Some(vol_map) = vol_def.as_mapping() {
            if let Some(driver) = vol_map.get(&Value::String("driver".to_string())) {
                if driver.as_str() == Some("local") {
                    // Check driver_opts for bind mounts
                    if let Some(opts) = vol_map.get(&Value::String("driver_opts".to_string())) {
                        if let Some(opts_map) = opts.as_mapping() {
                            if let Some(device) =
                                opts_map.get(&Value::String("device".to_string()))
                            {
                                if let Some(path) = device.as_str() {
                                    check_denied_path(&format!("volume:{}", name), path)?;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    Ok(())
}

/// Validate the networks section.
fn validate_networks_section(networks: &Value) -> Result<(), RociError> {
    match networks {
        Value::Mapping(_) => Ok(()),
        Value::Null => Ok(()),
        _ => Err(RociError::Validation(
            "'networks' section must be a mapping".to_string(),
        )),
    }
}

/// Extended validation options.
#[derive(Debug, Clone, Default)]
pub struct ValidationOptions {
    /// Allow privileged containers.
    pub allow_privileged: bool,
    /// Allow host network mode.
    pub allow_host_network: bool,
    /// Additional denied volume paths.
    pub additional_denied_paths: Vec<String>,
}

/// Validate compose with custom options.
pub fn validate_compose_with_options(
    compose_yml: &str,
    options: &ValidationOptions,
) -> Result<(), RociError> {
    // First do basic validation
    validate_compose(compose_yml)?;

    // Parse again for extended checks
    let value: Value = serde_yaml::from_str(compose_yml)
        .map_err(|e| RociError::Validation(format!("Invalid YAML: {}", e)))?;

    let root = value.as_mapping().ok_or_else(|| {
        RociError::Validation("Compose file must be a YAML mapping".to_string())
    })?;

    // Check services for extended options
    if let Some(services) = root.get(&Value::String("services".to_string())) {
        if let Some(services_map) = services.as_mapping() {
            for (service_name, service_def) in services_map {
                let name = service_name.as_str().unwrap_or("<unknown>");

                if let Some(service_map) = service_def.as_mapping() {
                    // Check privileged mode
                    if !options.allow_privileged {
                        if let Some(privileged) =
                            service_map.get(&Value::String("privileged".to_string()))
                        {
                            if privileged.as_bool() == Some(true) {
                                return Err(RociError::Validation(format!(
                                    "Service '{}' uses privileged mode which is not allowed",
                                    name
                                )));
                            }
                        }
                    }

                    // Check host network mode
                    if !options.allow_host_network {
                        if let Some(network_mode) =
                            service_map.get(&Value::String("network_mode".to_string()))
                        {
                            if network_mode.as_str() == Some("host") {
                                return Err(RociError::Validation(format!(
                                    "Service '{}' uses host network mode which is not allowed",
                                    name
                                )));
                            }
                        }
                    }

                    // Check additional denied paths in volumes
                    if !options.additional_denied_paths.is_empty() {
                        if let Some(volumes) =
                            service_map.get(&Value::String("volumes".to_string()))
                        {
                            check_additional_denied_paths(name, volumes, options)?;
                        }
                    }
                }
            }
        }
    }

    Ok(())
}

/// Check volumes against additional denied paths.
fn check_additional_denied_paths(
    service_name: &str,
    volumes: &Value,
    options: &ValidationOptions,
) -> Result<(), RociError> {
    let volumes_list = match volumes.as_sequence() {
        Some(seq) => seq,
        None => return Ok(()),
    };

    for volume in volumes_list {
        let host_path = match volume {
            Value::String(vol_str) => {
                let parts: Vec<&str> = vol_str.split(':').collect();
                if parts.len() >= 2 && parts[0].starts_with('/') {
                    Some(parts[0])
                } else {
                    None
                }
            }
            Value::Mapping(vol_map) => {
                let vol_type = vol_map
                    .get(&Value::String("type".to_string()))
                    .and_then(|v| v.as_str())
                    .unwrap_or("volume");

                if vol_type == "bind" {
                    vol_map
                        .get(&Value::String("source".to_string()))
                        .and_then(|v| v.as_str())
                } else {
                    None
                }
            }
            _ => None,
        };

        if let Some(path) = host_path {
            for denied in &options.additional_denied_paths {
                if path == denied || path.starts_with(&format!("{}/", denied)) {
                    return Err(RociError::Validation(format!(
                        "Service '{}' has volume mount to denied path: {}",
                        service_name, path
                    )));
                }
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_valid_compose() {
        let yaml = r#"
services:
  web:
    image: nginx:latest
    ports:
      - "80:80"
"#;

        assert!(validate_compose(yaml).is_ok());
    }

    #[test]
    fn test_invalid_yaml() {
        let yaml = "not: valid: yaml: [";
        assert!(validate_compose(yaml).is_err());
    }

    #[test]
    fn test_missing_services() {
        let yaml = r#"
volumes:
  data:
"#;

        let result = validate_compose(yaml);
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("services"));
    }

    #[test]
    fn test_empty_services() {
        let yaml = r#"
services: {}
"#;

        let result = validate_compose(yaml);
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("empty"));
    }

    #[test]
    fn test_service_without_image_or_build() {
        let yaml = r#"
services:
  web:
    ports:
      - "80:80"
"#;

        let result = validate_compose(yaml);
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("image"));
    }

    #[test]
    fn test_denied_volume_path() {
        let yaml = r#"
services:
  web:
    image: nginx
    volumes:
      - /etc:/etc:ro
"#;

        let result = validate_compose(yaml);
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("denied"));
    }

    #[test]
    fn test_denied_volume_subpath() {
        let yaml = r#"
services:
  web:
    image: nginx
    volumes:
      - /etc/nginx:/etc/nginx
"#;

        let result = validate_compose(yaml);
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("denied"));
    }

    #[test]
    fn test_valid_volume_path() {
        let yaml = r#"
services:
  web:
    image: nginx
    volumes:
      - /data/app:/app
"#;

        assert!(validate_compose(yaml).is_ok());
    }

    #[test]
    fn test_named_volume() {
        let yaml = r#"
services:
  web:
    image: nginx
    volumes:
      - web_data:/var/www

volumes:
  web_data:
"#;

        assert!(validate_compose(yaml).is_ok());
    }

    #[test]
    fn test_long_syntax_volume() {
        let yaml = r#"
services:
  web:
    image: nginx
    volumes:
      - type: bind
        source: /data/app
        target: /app
"#;

        assert!(validate_compose(yaml).is_ok());
    }

    #[test]
    fn test_long_syntax_denied_volume() {
        let yaml = r#"
services:
  web:
    image: nginx
    volumes:
      - type: bind
        source: /etc
        target: /app/etc
"#;

        let result = validate_compose(yaml);
        assert!(result.is_err());
    }

    #[test]
    fn test_invalid_port() {
        let yaml = r#"
services:
  web:
    image: nginx
    ports:
      - "80:99999"
"#;

        let result = validate_compose(yaml);
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("port"));
    }

    #[test]
    fn test_valid_port_formats() {
        let yaml = r#"
services:
  web:
    image: nginx
    ports:
      - "8080:80"
      - "127.0.0.1:8443:443"
      - "3000"
      - "8000-8100:8000-8100"
      - "9000:9000/udp"
"#;

        assert!(validate_compose(yaml).is_ok());
    }

    #[test]
    fn test_extension_fields() {
        let yaml = r#"
x-common: &common
  restart: always

services:
  web:
    <<: *common
    image: nginx
"#;

        assert!(validate_compose(yaml).is_ok());
    }

    #[test]
    fn test_with_options_privileged() {
        let yaml = r#"
services:
  web:
    image: nginx
    privileged: true
"#;

        // Default options should reject privileged
        let result = validate_compose_with_options(yaml, &ValidationOptions::default());
        assert!(result.is_err());

        // With allow_privileged should pass
        let options = ValidationOptions {
            allow_privileged: true,
            ..Default::default()
        };
        assert!(validate_compose_with_options(yaml, &options).is_ok());
    }

    #[test]
    fn test_with_options_host_network() {
        let yaml = r#"
services:
  web:
    image: nginx
    network_mode: host
"#;

        // Default options should reject host network
        let result = validate_compose_with_options(yaml, &ValidationOptions::default());
        assert!(result.is_err());

        // With allow_host_network should pass
        let options = ValidationOptions {
            allow_host_network: true,
            ..Default::default()
        };
        assert!(validate_compose_with_options(yaml, &options).is_ok());
    }

    #[test]
    fn test_with_options_additional_denied_paths() {
        let yaml = r#"
services:
  web:
    image: nginx
    volumes:
      - /home/user:/data
"#;

        // Default options should pass
        assert!(validate_compose_with_options(yaml, &ValidationOptions::default()).is_ok());

        // With additional denied paths should fail
        let options = ValidationOptions {
            additional_denied_paths: vec!["/home".to_string()],
            ..Default::default()
        };
        let result = validate_compose_with_options(yaml, &options);
        assert!(result.is_err());
    }
}
