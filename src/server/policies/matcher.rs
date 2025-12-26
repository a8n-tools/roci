//! Policy matching functions.
//!
//! This module provides functions for matching agent registration requests
//! against various policy conditions.

use std::net::IpAddr;

use hickory_resolver::TokioResolver;
use ipnet::IpNet;
use totp_rs::{Algorithm, Secret, TOTP};
use tracing::{debug, warn};

/// Check if an IP address matches a CIDR network range.
///
/// # Arguments
///
/// * `ip` - The IP address to check
/// * `cidr` - The CIDR network range (e.g., "192.168.1.0/24")
///
/// # Returns
///
/// `true` if the IP is within the network range, `false` otherwise.
pub fn matches_cidr(ip: IpAddr, cidr: &str) -> bool {
    match cidr.parse::<IpNet>() {
        Ok(network) => {
            let result = network.contains(&ip);
            debug!("CIDR match: {} in {} = {}", ip, cidr, result);
            result
        }
        Err(e) => {
            warn!("Invalid CIDR format '{}': {}", cidr, e);
            false
        }
    }
}

/// Perform a reverse DNS lookup and match against a pattern.
///
/// # Arguments
///
/// * `ip` - The IP address to look up
/// * `pattern` - The pattern to match (supports `*` wildcards)
///
/// # Returns
///
/// `true` if the reverse DNS name matches the pattern, `false` otherwise.
pub async fn matches_reverse_dns(ip: IpAddr, pattern: &str) -> bool {
    // Create a resolver using system configuration
    let resolver = match TokioResolver::builder_tokio() {
        Ok(builder) => builder.build(),
        Err(e) => {
            warn!("Failed to create DNS resolver: {}", e);
            return false;
        }
    };

    // Perform reverse lookup
    match resolver.reverse_lookup(ip).await {
        Ok(names) => {
            for name in names.iter() {
                let hostname = name.to_string().trim_end_matches('.').to_lowercase();
                debug!("Reverse DNS for {}: {}", ip, hostname);

                if matches_pattern(&hostname, pattern) {
                    debug!("Pattern match: {} matches {}", hostname, pattern);
                    return true;
                }
            }
            debug!(
                "No reverse DNS match for {} against pattern {}",
                ip, pattern
            );
            false
        }
        Err(e) => {
            debug!("Reverse DNS lookup failed for {}: {}", ip, e);
            false
        }
    }
}

/// Match a hostname against a pattern with wildcard support.
///
/// # Arguments
///
/// * `hostname` - The hostname to check
/// * `pattern` - The pattern (e.g., "*.internal.corp.com")
///
/// # Returns
///
/// `true` if the hostname matches the pattern.
pub fn matches_pattern(hostname: &str, pattern: &str) -> bool {
    let hostname = hostname.to_lowercase();
    let pattern = pattern.to_lowercase();

    // Handle exact match
    if hostname == pattern {
        return true;
    }

    // Handle wildcard at start (e.g., "*.example.com")
    if let Some(suffix) = pattern.strip_prefix("*.") {
        // The hostname must end with the suffix and have at least one character before it
        if hostname.ends_with(&format!(".{}", suffix)) {
            return true;
        }
        // Also match if hostname equals the suffix exactly (for "*.example.com" matching "example.com")
        if hostname == suffix {
            return true;
        }
    }

    // Handle wildcard at end (e.g., "host-*")
    if let Some(prefix) = pattern.strip_suffix('*') {
        if hostname.starts_with(prefix) {
            return true;
        }
    }

    false
}

/// Validate a TOTP code against a secret.
///
/// # Arguments
///
/// * `secret` - The base32-encoded TOTP secret
/// * `code` - The 6-digit TOTP code to validate
///
/// # Returns
///
/// `true` if the code is valid, `false` otherwise.
pub fn validate_totp(secret: &str, code: &str) -> bool {
    // Parse the secret
    let secret = match Secret::Encoded(secret.to_string()).to_bytes() {
        Ok(s) => s,
        Err(e) => {
            warn!("Invalid TOTP secret format: {}", e);
            return false;
        }
    };

    // Create TOTP instance
    let totp = match TOTP::new(
        Algorithm::SHA1,
        6,
        1,
        30,
        secret,
        Some("ROCI".to_string()),
        "agent".to_string(),
    ) {
        Ok(t) => t,
        Err(e) => {
            warn!("Failed to create TOTP instance: {}", e);
            return false;
        }
    };

    // Validate the code
    let result = totp.check_current(code).unwrap_or(false);
    debug!("TOTP validation result: {}", result);
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::str::FromStr;

    #[test]
    fn test_matches_cidr_ipv4_in_range() {
        let ip = IpAddr::from_str("192.168.1.50").unwrap();
        assert!(matches_cidr(ip, "192.168.1.0/24"));
    }

    #[test]
    fn test_matches_cidr_ipv4_out_of_range() {
        let ip = IpAddr::from_str("192.168.2.50").unwrap();
        assert!(!matches_cidr(ip, "192.168.1.0/24"));
    }

    #[test]
    fn test_matches_cidr_ipv4_exact() {
        let ip = IpAddr::from_str("10.0.0.1").unwrap();
        assert!(matches_cidr(ip, "10.0.0.1/32"));
    }

    #[test]
    fn test_matches_cidr_ipv6() {
        let ip = IpAddr::from_str("2001:db8::1").unwrap();
        assert!(matches_cidr(ip, "2001:db8::/32"));
    }

    #[test]
    fn test_matches_cidr_invalid_format() {
        let ip = IpAddr::from_str("192.168.1.1").unwrap();
        assert!(!matches_cidr(ip, "not-a-cidr"));
    }

    #[test]
    fn test_matches_cidr_large_network() {
        let ip = IpAddr::from_str("10.255.255.255").unwrap();
        assert!(matches_cidr(ip, "10.0.0.0/8"));
    }

    #[test]
    fn test_matches_pattern_exact() {
        assert!(matches_pattern("host.example.com", "host.example.com"));
    }

    #[test]
    fn test_matches_pattern_wildcard_prefix() {
        assert!(matches_pattern(
            "server1.internal.corp.com",
            "*.internal.corp.com"
        ));
        assert!(matches_pattern(
            "a.b.internal.corp.com",
            "*.internal.corp.com"
        ));
    }

    #[test]
    fn test_matches_pattern_wildcard_prefix_no_match() {
        assert!(!matches_pattern(
            "external.other.com",
            "*.internal.corp.com"
        ));
    }

    #[test]
    fn test_matches_pattern_case_insensitive() {
        assert!(matches_pattern("HOST.EXAMPLE.COM", "host.example.com"));
        assert!(matches_pattern("host.example.com", "HOST.EXAMPLE.COM"));
    }

    #[test]
    fn test_matches_pattern_wildcard_suffix() {
        assert!(matches_pattern("docker-host-1", "docker-host-*"));
        assert!(matches_pattern("docker-host-prod", "docker-host-*"));
    }

    #[test]
    fn test_validate_totp_with_known_secret() {
        // This test uses a known secret and generates a code for it
        // Note: This is a time-based test that may be flaky
        // The secret must be at least 128 bits (16 bytes) for TOTP
        let secret = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ"; // 32 char = 20 bytes

        // Generate the current code
        let secret_bytes = Secret::Encoded(secret.to_string()).to_bytes().unwrap();
        let totp = TOTP::new(
            Algorithm::SHA1,
            6,
            1,
            30,
            secret_bytes,
            Some("ROCI".to_string()),
            "agent".to_string(),
        )
        .unwrap();

        let current_code = totp.generate_current().unwrap();

        // Validate it
        assert!(validate_totp(secret, &current_code));
    }

    #[test]
    fn test_validate_totp_invalid_code() {
        let secret = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";
        assert!(!validate_totp(secret, "000000"));
    }

    #[test]
    fn test_validate_totp_invalid_secret() {
        assert!(!validate_totp("not-valid-base32!!!", "123456"));
    }
}
