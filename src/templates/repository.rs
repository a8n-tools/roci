//! Git repository management for templates.
//!
//! Handles cloning, updating, and reading templates from Git repositories.

use std::fs;
use std::path::{Path, PathBuf};

use git2::{FetchOptions, Repository, ResetType};
use regex::Regex;
use tracing::{debug, info};
use walkdir::WalkDir;

use crate::error::RociError;

/// Default branch to use for template repositories.
const DEFAULT_BRANCH: &str = "main";

/// Information about an available template.
#[derive(Debug, Clone)]
pub struct TemplateInfo {
    /// Template name (directory name).
    pub name: String,
    /// Available versions for this template.
    pub versions: Vec<String>,
    /// Path to the template directory.
    pub path: PathBuf,
    /// Optional description from template metadata.
    pub description: Option<String>,
}

/// Manages a Git repository containing templates.
#[derive(Debug)]
pub struct TemplateRepository {
    /// URL of the Git repository.
    url: String,
    /// Local path where the repository is cloned.
    local_path: PathBuf,
    /// Branch to use.
    branch: String,
}

impl TemplateRepository {
    /// Create a new template repository reference.
    ///
    /// # Arguments
    /// * `url` - Git repository URL (https:// or git://)
    /// * `local_path` - Local directory to clone into
    pub fn new(url: &str, local_path: PathBuf) -> Self {
        Self {
            url: url.to_string(),
            local_path,
            branch: DEFAULT_BRANCH.to_string(),
        }
    }

    /// Create a repository with a specific branch.
    pub fn with_branch(mut self, branch: &str) -> Self {
        self.branch = branch.to_string();
        self
    }

    /// Get the local path of the repository.
    pub fn local_path(&self) -> &Path {
        &self.local_path
    }

    /// Get the repository URL.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Check if the repository is already cloned locally.
    pub fn is_cloned(&self) -> bool {
        self.local_path.exists() && self.local_path.join(".git").exists()
    }

    /// Clone or update the repository.
    ///
    /// If the repository doesn't exist locally, it will be cloned.
    /// If it exists, it will be updated with the latest changes.
    pub fn sync(&self) -> Result<(), RociError> {
        if self.is_cloned() {
            self.update()
        } else {
            self.clone_repo()
        }
    }

    /// Clone the repository.
    fn clone_repo(&self) -> Result<(), RociError> {
        info!("Cloning template repository from {} to {:?}", self.url, self.local_path);

        // Create parent directory if needed
        if let Some(parent) = self.local_path.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                RociError::Template(format!(
                    "Failed to create directory {:?}: {}",
                    parent, e
                ))
            })?;
        }

        // Clone the repository
        Repository::clone(&self.url, &self.local_path).map_err(|e| {
            RociError::Template(format!(
                "Failed to clone repository {}: {}",
                self.url, e
            ))
        })?;

        info!("Repository cloned successfully");
        Ok(())
    }

    /// Update an existing repository by fetching and fast-forwarding.
    fn update(&self) -> Result<(), RociError> {
        info!("Updating template repository at {:?}", self.local_path);

        let repo = Repository::open(&self.local_path).map_err(|e| {
            RociError::Template(format!(
                "Failed to open repository at {:?}: {}",
                self.local_path, e
            ))
        })?;

        // Find the remote
        let mut remote = repo.find_remote("origin").map_err(|e| {
            RociError::Template(format!("Failed to find remote 'origin': {}", e))
        })?;

        // Fetch from origin
        let mut fetch_options = FetchOptions::new();
        remote
            .fetch(&[&self.branch], Some(&mut fetch_options), None)
            .map_err(|e| {
                RociError::Template(format!("Failed to fetch from origin: {}", e))
            })?;

        // Get the fetch head
        let fetch_head = repo.find_reference("FETCH_HEAD").map_err(|e| {
            RociError::Template(format!("Failed to find FETCH_HEAD: {}", e))
        })?;

        let fetch_commit = repo
            .reference_to_annotated_commit(&fetch_head)
            .map_err(|e| {
                RociError::Template(format!("Failed to get fetch commit: {}", e))
            })?;

        // Reset to the fetched commit (fast-forward)
        let object = repo
            .find_object(fetch_commit.id(), None)
            .map_err(|e| RociError::Template(format!("Failed to find object: {}", e)))?;

        repo.reset(&object, ResetType::Hard, None)
            .map_err(|e| RociError::Template(format!("Failed to reset: {}", e)))?;

        info!("Repository updated successfully");
        Ok(())
    }

    /// List all available templates in the repository.
    pub fn list_templates(&self) -> Result<Vec<TemplateInfo>, RociError> {
        if !self.is_cloned() {
            return Err(RociError::Template(
                "Repository not cloned. Call sync() first.".to_string(),
            ));
        }

        let mut templates = Vec::new();

        // Read top-level directories as template names
        let entries = fs::read_dir(&self.local_path).map_err(|e| {
            RociError::Template(format!(
                "Failed to read repository directory {:?}: {}",
                self.local_path, e
            ))
        })?;

        for entry in entries {
            let entry = entry.map_err(|e| {
                RociError::Template(format!("Failed to read directory entry: {}", e))
            })?;

            let path = entry.path();

            // Skip hidden directories and files
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with('.') {
                continue;
            }

            // Only process directories
            if !path.is_dir() {
                continue;
            }

            // Find available versions
            let versions = self.find_versions(&path)?;
            if versions.is_empty() {
                debug!("Skipping {} - no template versions found", name);
                continue;
            }

            // Try to read description from metadata
            let description = self.read_template_description(&path);

            templates.push(TemplateInfo {
                name,
                versions,
                path,
                description,
            });
        }

        templates.sort_by(|a, b| a.name.cmp(&b.name));
        info!("Found {} templates", templates.len());

        Ok(templates)
    }

    /// Find available versions for a template.
    ///
    /// Looks for files matching patterns like:
    /// - template-v1.yml, template-v2.yml
    /// - compose-v1.0.yml, compose-v2.1.yml
    /// - v1/compose.yml, v2/compose.yml
    fn find_versions(&self, dir: &Path) -> Result<Vec<String>, RociError> {
        let mut versions = Vec::new();

        // Pattern for versioned files: template-v1.yml, compose-v2.0.yml, etc.
        let file_pattern = Regex::new(r"(?:template|compose)-v([\d.]+)\.(?:ya?ml|ncl)$")
            .expect("Invalid regex pattern");

        // Pattern for version directories: v1/, v2.0/, etc.
        let dir_pattern = Regex::new(r"^v([\d.]+)$").expect("Invalid regex pattern");

        for entry in WalkDir::new(dir).max_depth(2).into_iter().filter_map(|e| e.ok()) {
            let path = entry.path();
            let name = path.file_name().unwrap_or_default().to_string_lossy();

            if path.is_file() {
                // Check for versioned template files
                if let Some(caps) = file_pattern.captures(&name) {
                    if let Some(version) = caps.get(1) {
                        let v = version.as_str().to_string();
                        if !versions.contains(&v) {
                            versions.push(v);
                        }
                    }
                }
            } else if path.is_dir() && path.parent() == Some(dir) {
                // Check for version subdirectories
                if let Some(caps) = dir_pattern.captures(&name) {
                    if let Some(version) = caps.get(1) {
                        // Verify there's a compose file in this directory
                        let compose_path = path.join("compose.yml");
                        let compose_yaml_path = path.join("compose.yaml");
                        let template_path = path.join("template.yml");

                        if compose_path.exists()
                            || compose_yaml_path.exists()
                            || template_path.exists()
                        {
                            let v = version.as_str().to_string();
                            if !versions.contains(&v) {
                                versions.push(v);
                            }
                        }
                    }
                }
            }
        }

        // Also check for a default compose.yml without version
        let default_compose = dir.join("compose.yml");
        let default_compose_yaml = dir.join("compose.yaml");
        let default_template = dir.join("template.yml");

        if default_compose.exists() || default_compose_yaml.exists() || default_template.exists() {
            if !versions.contains(&"latest".to_string()) {
                versions.push("latest".to_string());
            }
        }

        // Sort versions (latest first, then reverse semantic order)
        versions.sort_by(|a, b| {
            if a == "latest" {
                std::cmp::Ordering::Less
            } else if b == "latest" {
                std::cmp::Ordering::Greater
            } else {
                // Simple version comparison (not full semver)
                b.cmp(a)
            }
        });

        Ok(versions)
    }

    /// Read template description from metadata file.
    fn read_template_description(&self, dir: &Path) -> Option<String> {
        // Try to read from README.md
        let readme = dir.join("README.md");
        if readme.exists() {
            if let Ok(content) = fs::read_to_string(&readme) {
                // Extract first paragraph as description
                let lines: Vec<&str> = content.lines().collect();
                for line in lines {
                    let trimmed = line.trim();
                    if !trimmed.is_empty() && !trimmed.starts_with('#') {
                        return Some(trimmed.to_string());
                    }
                }
            }
        }

        // Try to read from metadata.yml
        let metadata = dir.join("metadata.yml");
        if metadata.exists() {
            if let Ok(content) = fs::read_to_string(&metadata) {
                if let Ok(meta) = serde_yaml::from_str::<serde_yaml::Value>(&content) {
                    if let Some(desc) = meta.get("description") {
                        return desc.as_str().map(String::from);
                    }
                }
            }
        }

        None
    }

    /// Get a specific template file.
    ///
    /// # Arguments
    /// * `name` - Template name (directory name)
    /// * `version` - Version string (e.g., "1.0", "latest")
    pub fn get_template(&self, name: &str, version: &str) -> Result<String, RociError> {
        if !self.is_cloned() {
            return Err(RociError::Template(
                "Repository not cloned. Call sync() first.".to_string(),
            ));
        }

        let template_dir = self.local_path.join(name);
        if !template_dir.exists() {
            return Err(RociError::Template(format!(
                "Template '{}' not found",
                name
            )));
        }

        // Try different file patterns based on version
        let possible_files = if version == "latest" {
            vec![
                template_dir.join("compose.yml"),
                template_dir.join("compose.yaml"),
                template_dir.join("template.yml"),
                template_dir.join("template.yaml"),
            ]
        } else {
            vec![
                // Version subdirectory
                template_dir.join(format!("v{}", version)).join("compose.yml"),
                template_dir.join(format!("v{}", version)).join("compose.yaml"),
                template_dir.join(format!("v{}", version)).join("template.yml"),
                // Versioned files
                template_dir.join(format!("template-v{}.yml", version)),
                template_dir.join(format!("template-v{}.yaml", version)),
                template_dir.join(format!("compose-v{}.yml", version)),
                template_dir.join(format!("compose-v{}.yaml", version)),
            ]
        };

        for file_path in possible_files {
            if file_path.exists() {
                debug!("Loading template from {:?}", file_path);
                let content = fs::read_to_string(&file_path).map_err(|e| {
                    RociError::Template(format!(
                        "Failed to read template file {:?}: {}",
                        file_path, e
                    ))
                })?;
                return Ok(content);
            }
        }

        Err(RociError::Template(format!(
            "Template '{}' version '{}' not found",
            name, version
        )))
    }

    /// Get the path to a template directory.
    pub fn get_template_path(&self, name: &str) -> Option<PathBuf> {
        let path = self.local_path.join(name);
        if path.exists() && path.is_dir() {
            Some(path)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_template_repository_new() {
        let temp_dir = TempDir::new().unwrap();
        let repo = TemplateRepository::new(
            "https://github.com/example/templates.git",
            temp_dir.path().to_path_buf(),
        );

        assert_eq!(repo.url(), "https://github.com/example/templates.git");
        assert_eq!(repo.local_path(), temp_dir.path());
        assert!(!repo.is_cloned());
    }

    #[test]
    fn test_template_repository_with_branch() {
        let temp_dir = TempDir::new().unwrap();
        let repo = TemplateRepository::new(
            "https://github.com/example/templates.git",
            temp_dir.path().to_path_buf(),
        )
        .with_branch("develop");

        assert_eq!(repo.branch, "develop");
    }

    #[test]
    fn test_find_versions_from_files() {
        let temp_dir = TempDir::new().unwrap();
        let template_dir = temp_dir.path().join("nginx");
        fs::create_dir_all(&template_dir).unwrap();

        // Create versioned template files
        fs::write(template_dir.join("template-v1.yml"), "version: 1").unwrap();
        fs::write(template_dir.join("template-v2.0.yml"), "version: 2.0").unwrap();
        fs::write(template_dir.join("compose-v3.1.yml"), "version: 3.1").unwrap();

        let repo = TemplateRepository::new(
            "https://example.com/templates.git",
            temp_dir.path().to_path_buf(),
        );

        let versions = repo.find_versions(&template_dir).unwrap();

        assert!(versions.contains(&"1".to_string()));
        assert!(versions.contains(&"2.0".to_string()));
        assert!(versions.contains(&"3.1".to_string()));
    }

    #[test]
    fn test_find_versions_from_directories() {
        let temp_dir = TempDir::new().unwrap();
        let template_dir = temp_dir.path().join("postgres");
        fs::create_dir_all(&template_dir).unwrap();

        // Create version subdirectories
        let v1_dir = template_dir.join("v1");
        let v2_dir = template_dir.join("v2.0");
        fs::create_dir_all(&v1_dir).unwrap();
        fs::create_dir_all(&v2_dir).unwrap();

        fs::write(v1_dir.join("compose.yml"), "version: '3'").unwrap();
        fs::write(v2_dir.join("compose.yml"), "version: '3'").unwrap();

        let repo = TemplateRepository::new(
            "https://example.com/templates.git",
            temp_dir.path().to_path_buf(),
        );

        let versions = repo.find_versions(&template_dir).unwrap();

        assert!(versions.contains(&"1".to_string()));
        assert!(versions.contains(&"2.0".to_string()));
    }

    #[test]
    fn test_find_versions_latest() {
        let temp_dir = TempDir::new().unwrap();
        let template_dir = temp_dir.path().join("redis");
        fs::create_dir_all(&template_dir).unwrap();

        // Create default compose file
        fs::write(template_dir.join("compose.yml"), "version: '3'").unwrap();

        let repo = TemplateRepository::new(
            "https://example.com/templates.git",
            temp_dir.path().to_path_buf(),
        );

        let versions = repo.find_versions(&template_dir).unwrap();

        assert!(versions.contains(&"latest".to_string()));
    }

    #[test]
    fn test_get_template() {
        let temp_dir = TempDir::new().unwrap();

        // Create a fake repository structure
        let nginx_dir = temp_dir.path().join("nginx");
        fs::create_dir_all(&nginx_dir).unwrap();

        // Create .git directory to simulate cloned repo
        fs::create_dir_all(temp_dir.path().join(".git")).unwrap();

        let template_content = r#"
services:
  web:
    image: nginx:latest
"#;
        fs::write(nginx_dir.join("compose.yml"), template_content).unwrap();

        let repo = TemplateRepository::new(
            "https://example.com/templates.git",
            temp_dir.path().to_path_buf(),
        );

        let content = repo.get_template("nginx", "latest").unwrap();
        assert!(content.contains("nginx:latest"));
    }

    #[test]
    fn test_get_template_versioned() {
        let temp_dir = TempDir::new().unwrap();

        // Create a fake repository structure
        let nginx_dir = temp_dir.path().join("nginx");
        fs::create_dir_all(&nginx_dir).unwrap();

        // Create .git directory to simulate cloned repo
        fs::create_dir_all(temp_dir.path().join(".git")).unwrap();

        // Create versioned template
        fs::write(
            nginx_dir.join("template-v2.yml"),
            "image: nginx:2.0",
        )
        .unwrap();

        let repo = TemplateRepository::new(
            "https://example.com/templates.git",
            temp_dir.path().to_path_buf(),
        );

        let content = repo.get_template("nginx", "2").unwrap();
        assert!(content.contains("nginx:2.0"));
    }

    #[test]
    fn test_list_templates() {
        let temp_dir = TempDir::new().unwrap();

        // Create .git directory to simulate cloned repo
        fs::create_dir_all(temp_dir.path().join(".git")).unwrap();

        // Create template directories
        let nginx_dir = temp_dir.path().join("nginx");
        let postgres_dir = temp_dir.path().join("postgres");
        fs::create_dir_all(&nginx_dir).unwrap();
        fs::create_dir_all(&postgres_dir).unwrap();

        fs::write(nginx_dir.join("compose.yml"), "nginx").unwrap();
        fs::write(postgres_dir.join("compose.yml"), "postgres").unwrap();

        let repo = TemplateRepository::new(
            "https://example.com/templates.git",
            temp_dir.path().to_path_buf(),
        );

        let templates = repo.list_templates().unwrap();

        assert_eq!(templates.len(), 2);
        assert!(templates.iter().any(|t| t.name == "nginx"));
        assert!(templates.iter().any(|t| t.name == "postgres"));
    }
}
