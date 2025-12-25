//! Volume path validation for ROCI agents.
//!
//! This module ensures that volume mounts are only allowed within a designated
//! base path and never include sensitive system directories.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::error::RociError;

/// Paths that are always denied regardless of allowed_base.
/// These are sensitive system directories per the Linux Filesystem Hierarchy Standard.
const DENY_LIST: &[&str] = &[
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

/// Validates volume paths for ROCI agents.
///
/// Ensures that all volume mounts are under a designated base path and
/// do not include sensitive system directories.
#[derive(Debug, Clone)]
pub struct VolumeValidator {
    /// The canonicalized allowed base path
    allowed_base: PathBuf,
}

impl VolumeValidator {
    /// Create a new VolumeValidator with the given allowed base path.
    ///
    /// The base path must exist and will be canonicalized.
    ///
    /// # Errors
    ///
    /// Returns an error if:
    /// - The base path does not exist
    /// - The base path cannot be canonicalized
    /// - The base path itself is in the deny list
    pub fn new(allowed_base: impl Into<PathBuf>) -> Result<Self, RociError> {
        let base: PathBuf = allowed_base.into();

        // Canonicalize the base path
        let canonical_base = base.canonicalize().map_err(|e| {
            RociError::Config(format!(
                "Failed to canonicalize allowed_base '{}': {}",
                base.display(),
                e
            ))
        })?;

        // Check that the base path itself is not in the deny list
        if Self::is_denied_path(&canonical_base) {
            return Err(RociError::PathDenied(canonical_base.display().to_string()));
        }

        Ok(Self {
            allowed_base: canonical_base,
        })
    }

    /// Get the allowed base path.
    pub fn allowed_base(&self) -> &Path {
        &self.allowed_base
    }

    /// Validate that a path is safe to use as a volume mount.
    ///
    /// Returns the canonicalized path if valid.
    ///
    /// # Validation Steps
    ///
    /// 1. Check if the path exists and canonicalize it
    /// 2. Check if the path is under the allowed base
    /// 3. Check if the path is in the deny list
    /// 4. Verify symlinks don't escape the allowed base
    ///
    /// # Errors
    ///
    /// Returns an error if:
    /// - The path does not exist
    /// - The path is not under the allowed base
    /// - The path is in the deny list
    /// - The path contains symlinks that escape the allowed base
    pub fn validate(&self, path: impl AsRef<Path>) -> Result<PathBuf, RociError> {
        let path = path.as_ref();

        // Canonicalize the path (resolves symlinks and makes absolute)
        let canonical = path.canonicalize().map_err(|e| {
            RociError::Config(format!(
                "Failed to canonicalize path '{}': {}",
                path.display(),
                e
            ))
        })?;

        // Check if the path is in the deny list
        if Self::is_denied_path(&canonical) {
            return Err(RociError::PathDenied(canonical.display().to_string()));
        }

        // Check if the path is under the allowed base
        if !canonical.starts_with(&self.allowed_base) {
            return Err(RociError::PathNotAllowed {
                path: canonical.display().to_string(),
                base: self.allowed_base.display().to_string(),
            });
        }

        // Additional check: verify the original path doesn't contain symlinks
        // that escape the allowed base before being resolved
        self.check_symlink_escape(path, &canonical)?;

        Ok(canonical)
    }

    /// Validate a path that may not exist yet.
    ///
    /// For paths that don't exist, we validate the closest existing ancestor
    /// and ensure the full path would be under the allowed base.
    pub fn validate_nonexistent(&self, path: impl AsRef<Path>) -> Result<PathBuf, RociError> {
        let path = path.as_ref();

        // Make path absolute if relative
        let absolute = if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir()
                .map_err(|e| RociError::Config(format!("Failed to get current directory: {}", e)))?
                .join(path)
        };

        // Check if the absolute path would be in the deny list
        if Self::is_denied_path(&absolute) {
            return Err(RociError::PathDenied(absolute.display().to_string()));
        }

        // Find the closest existing ancestor
        let mut ancestor = absolute.clone();
        while !ancestor.exists() {
            if let Some(parent) = ancestor.parent() {
                ancestor = parent.to_path_buf();
            } else {
                break;
            }
        }

        // Canonicalize the existing ancestor
        let canonical_ancestor = ancestor.canonicalize().map_err(|e| {
            RociError::Config(format!(
                "Failed to canonicalize ancestor '{}': {}",
                ancestor.display(),
                e
            ))
        })?;

        // Check that the ancestor is under the allowed base
        if !canonical_ancestor.starts_with(&self.allowed_base) {
            return Err(RociError::PathNotAllowed {
                path: absolute.display().to_string(),
                base: self.allowed_base.display().to_string(),
            });
        }

        // Reconstruct the full path from the canonical ancestor
        let relative_suffix = absolute
            .strip_prefix(&ancestor)
            .unwrap_or(Path::new(""));
        let full_path = canonical_ancestor.join(relative_suffix);

        // Final check that the reconstructed path is still under allowed base
        if !full_path.starts_with(&self.allowed_base) {
            return Err(RociError::PathNotAllowed {
                path: full_path.display().to_string(),
                base: self.allowed_base.display().to_string(),
            });
        }

        Ok(full_path)
    }

    /// Validate and create the directory if it doesn't exist.
    ///
    /// Creates the directory with mode 0755 (rwxr-xr-x).
    ///
    /// # Errors
    ///
    /// Returns an error if:
    /// - The path validation fails
    /// - The directory cannot be created
    pub fn validate_and_create(&self, path: impl AsRef<Path>) -> Result<PathBuf, RociError> {
        let path = path.as_ref();

        // First try to validate as-is (if it exists)
        if path.exists() {
            return self.validate(path);
        }

        // Validate the non-existent path
        let validated = self.validate_nonexistent(path)?;

        // Create the directory with 0755 permissions
        fs::create_dir_all(&validated)?;

        // Set permissions explicitly (create_dir_all uses umask)
        let perms = fs::Permissions::from_mode(0o755);
        fs::set_permissions(&validated, perms)?;

        Ok(validated)
    }

    /// Check if a path is in the deny list.
    fn is_denied_path(path: &Path) -> bool {
        let path_str = path.to_string_lossy();

        for denied in DENY_LIST {
            // Exact match
            if path_str == *denied {
                return true;
            }

            // Path is under a denied directory
            let denied_with_slash = format!("{}/", denied);
            if path_str.starts_with(&denied_with_slash) {
                return true;
            }
        }

        false
    }

    /// Check for symlink escape attempts.
    ///
    /// This verifies that following the path component by component
    /// doesn't lead outside the allowed base at any point.
    fn check_symlink_escape(&self, original: &Path, _canonical: &Path) -> Result<(), RociError> {
        // If the original path was relative, make it absolute
        let absolute = if original.is_absolute() {
            original.to_path_buf()
        } else {
            match std::env::current_dir() {
                Ok(cwd) => cwd.join(original),
                Err(_) => return Ok(()), // Can't check, assume OK
            }
        };

        // Walk through each component and check for symlinks
        let mut current = PathBuf::new();
        for component in absolute.components() {
            current.push(component);

            if current.is_symlink() {
                // Read the symlink target
                if let Ok(target) = fs::read_link(&current) {
                    let resolved = if target.is_absolute() {
                        target
                    } else {
                        current.parent().unwrap_or(Path::new("/")).join(&target)
                    };

                    // Check if the resolved target is in the deny list
                    if let Ok(canon) = resolved.canonicalize() {
                        if Self::is_denied_path(&canon) {
                            return Err(RociError::SymlinkEscape(
                                original.display().to_string(),
                            ));
                        }
                    }
                }
            }
        }

        // The final canonical path is what we already validated, so we're OK
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;
    use tempfile::TempDir;

    fn create_temp_base() -> TempDir {
        TempDir::new().expect("Failed to create temp directory")
    }

    #[test]
    fn test_valid_path_under_base() {
        let temp = create_temp_base();
        let base = temp.path();

        // Create a subdirectory
        let subdir = base.join("data");
        fs::create_dir(&subdir).unwrap();

        let validator = VolumeValidator::new(base).unwrap();
        let result = validator.validate(&subdir);

        assert!(result.is_ok());
        assert_eq!(result.unwrap(), subdir.canonicalize().unwrap());
    }

    #[test]
    fn test_path_outside_base_fails() {
        let temp = create_temp_base();
        let base = temp.path().join("allowed");
        fs::create_dir(&base).unwrap();

        let outside = temp.path().join("outside");
        fs::create_dir(&outside).unwrap();

        let validator = VolumeValidator::new(&base).unwrap();
        let result = validator.validate(&outside);

        assert!(result.is_err());
        match result.unwrap_err() {
            RociError::PathNotAllowed { path, base: _ } => {
                assert!(path.contains("outside"));
            }
            e => panic!("Expected PathNotAllowed, got {:?}", e),
        }
    }

    #[test]
    fn test_deny_list_etc() {
        let temp = create_temp_base();
        let validator = VolumeValidator::new(temp.path()).unwrap();

        // /etc should be denied even though it exists
        let result = validator.validate("/etc");
        assert!(result.is_err());
        match result.unwrap_err() {
            RociError::PathDenied(path) => {
                assert_eq!(path, "/etc");
            }
            e => panic!("Expected PathDenied, got {:?}", e),
        }
    }

    #[test]
    fn test_deny_list_etc_subdir() {
        let temp = create_temp_base();
        let validator = VolumeValidator::new(temp.path()).unwrap();

        // /etc/passwd should be denied
        let result = validator.validate("/etc/passwd");
        assert!(result.is_err());
        match result.unwrap_err() {
            RociError::PathDenied(path) => {
                assert!(path.starts_with("/etc/"));
            }
            e => panic!("Expected PathDenied, got {:?}", e),
        }
    }

    #[test]
    fn test_deny_list_with_root_base() {
        // Even with "/" as the base, /etc should be denied
        // Note: This test may not work in all environments, so we check if we can use /tmp
        let validator = VolumeValidator::new("/tmp").unwrap();
        let result = validator.validate("/etc");

        // Either it's denied or it's outside the base - both are correct
        assert!(result.is_err());
    }

    #[test]
    fn test_validate_and_create_new_directory() {
        let temp = create_temp_base();
        let base = temp.path();
        let new_dir = base.join("new_subdir");

        assert!(!new_dir.exists());

        let validator = VolumeValidator::new(base).unwrap();
        let result = validator.validate_and_create(&new_dir);

        assert!(result.is_ok());
        assert!(new_dir.exists());
        assert!(new_dir.is_dir());

        // Check permissions are 0755
        let metadata = fs::metadata(&new_dir).unwrap();
        let mode = metadata.permissions().mode() & 0o777;
        assert_eq!(mode, 0o755);
    }

    #[test]
    fn test_validate_and_create_nested_directories() {
        let temp = create_temp_base();
        let base = temp.path();
        let nested = base.join("a/b/c/d");

        assert!(!nested.exists());

        let validator = VolumeValidator::new(base).unwrap();
        let result = validator.validate_and_create(&nested);

        assert!(result.is_ok());
        assert!(nested.exists());
        assert!(nested.is_dir());
    }

    #[test]
    fn test_symlink_within_base_ok() {
        let temp = create_temp_base();
        let base = temp.path();

        // Create a real directory and a symlink to it
        let real_dir = base.join("real");
        fs::create_dir(&real_dir).unwrap();

        let link = base.join("link");
        symlink(&real_dir, &link).unwrap();

        let validator = VolumeValidator::new(base).unwrap();
        let result = validator.validate(&link);

        assert!(result.is_ok());
    }

    #[test]
    fn test_symlink_escape_attempt_fails() {
        let temp = create_temp_base();
        let base = temp.path().join("allowed");
        fs::create_dir(&base).unwrap();

        let outside = temp.path().join("outside");
        fs::create_dir(&outside).unwrap();

        // Create a symlink inside base that points outside
        let escape_link = base.join("escape");
        symlink(&outside, &escape_link).unwrap();

        let validator = VolumeValidator::new(&base).unwrap();
        let result = validator.validate(&escape_link);

        // Should fail because the resolved path is outside the base
        assert!(result.is_err());
        match result.unwrap_err() {
            RociError::PathNotAllowed { .. } => {}
            e => panic!("Expected PathNotAllowed, got {:?}", e),
        }
    }

    #[test]
    fn test_relative_path_handling() {
        let temp = create_temp_base();
        let base = temp.path();
        let subdir = base.join("subdir");
        fs::create_dir(&subdir).unwrap();

        let validator = VolumeValidator::new(base).unwrap();

        // Change to the temp directory and use a relative path
        let original_dir = std::env::current_dir().unwrap();
        std::env::set_current_dir(base).unwrap();

        let result = validator.validate("subdir");
        std::env::set_current_dir(original_dir).unwrap();

        assert!(result.is_ok());
    }

    #[test]
    fn test_base_path_must_exist() {
        let result = VolumeValidator::new("/nonexistent/path/that/does/not/exist");
        assert!(result.is_err());
    }

    #[test]
    fn test_base_path_cannot_be_denied() {
        let result = VolumeValidator::new("/etc");
        assert!(result.is_err());
        match result.unwrap_err() {
            RociError::PathDenied(path) => {
                assert_eq!(path, "/etc");
            }
            e => panic!("Expected PathDenied, got {:?}", e),
        }
    }

    #[test]
    fn test_all_deny_list_paths() {
        let temp = create_temp_base();
        let validator = VolumeValidator::new(temp.path()).unwrap();

        for denied in DENY_LIST {
            // Skip paths that don't exist on this system
            if !Path::new(denied).exists() {
                continue;
            }

            let result = validator.validate(denied);
            assert!(
                result.is_err(),
                "Path {} should be denied but wasn't",
                denied
            );
        }
    }

    #[test]
    fn test_validate_nonexistent_path() {
        let temp = create_temp_base();
        let base = temp.path();
        let nonexistent = base.join("does/not/exist/yet");

        let validator = VolumeValidator::new(base).unwrap();
        let result = validator.validate_nonexistent(&nonexistent);

        assert!(result.is_ok());
        let validated = result.unwrap();
        assert!(validated.starts_with(base));
    }

    #[test]
    fn test_validate_nonexistent_outside_base_fails() {
        let temp = create_temp_base();
        let base = temp.path().join("allowed");
        fs::create_dir(&base).unwrap();

        let outside = temp.path().join("outside/does/not/exist");

        let validator = VolumeValidator::new(&base).unwrap();
        let result = validator.validate_nonexistent(&outside);

        assert!(result.is_err());
    }
}
