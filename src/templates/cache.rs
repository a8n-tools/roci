//! Template caching to avoid repeated Git operations.
//!
//! Provides a caching layer over the template repository with
//! configurable cache duration and automatic refresh.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::RwLock;
use tracing::{debug, info};

use crate::error::RociError;

use super::parser::{TemplateConfig, TemplateParser};
use super::repository::{TemplateInfo, TemplateRepository};

/// Default cache duration (5 minutes).
const DEFAULT_CACHE_DURATION: Duration = Duration::from_secs(300);

/// Minimum time between sync attempts (1 minute).
const MIN_SYNC_INTERVAL: Duration = Duration::from_secs(60);

/// Cached template data.
#[derive(Debug, Clone)]
struct CachedTemplate {
    /// The parsed template configuration.
    config: TemplateConfig,
    /// When this entry was cached.
    cached_at: Instant,
}

/// Template cache that wraps a repository with caching.
pub struct TemplateCache {
    /// The underlying repository.
    repo: TemplateRepository,
    /// Template parser.
    parser: TemplateParser,
    /// Cache of parsed templates.
    template_cache: HashMap<String, CachedTemplate>,
    /// Cache of template list.
    list_cache: Option<(Vec<TemplateInfo>, Instant)>,
    /// Last time the repository was synced.
    last_sync: Option<Instant>,
    /// How long to cache templates.
    cache_duration: Duration,
    /// Whether auto-sync is enabled.
    auto_sync: bool,
}

impl TemplateCache {
    /// Create a new template cache.
    pub fn new(repo: TemplateRepository) -> Self {
        Self {
            repo,
            parser: TemplateParser::new(),
            template_cache: HashMap::new(),
            list_cache: None,
            last_sync: None,
            cache_duration: DEFAULT_CACHE_DURATION,
            auto_sync: true,
        }
    }

    /// Set the cache duration.
    pub fn with_cache_duration(mut self, duration: Duration) -> Self {
        self.cache_duration = duration;
        self
    }

    /// Enable or disable auto-sync.
    pub fn with_auto_sync(mut self, enabled: bool) -> Self {
        self.auto_sync = enabled;
        self
    }

    /// Create a cache from a repository URL.
    pub fn from_url(url: &str, local_path: PathBuf) -> Self {
        let repo = TemplateRepository::new(url, local_path);
        Self::new(repo)
    }

    /// Check if sync is needed and perform it if so.
    fn maybe_sync(&mut self) -> Result<bool, RociError> {
        if !self.auto_sync {
            return Ok(false);
        }

        let should_sync = match self.last_sync {
            None => true,
            Some(last) => last.elapsed() > MIN_SYNC_INTERVAL,
        };

        if should_sync {
            debug!("Syncing template repository");
            self.repo.sync()?;
            self.last_sync = Some(Instant::now());

            // Invalidate caches after sync
            self.template_cache.clear();
            self.list_cache = None;

            return Ok(true);
        }

        Ok(false)
    }

    /// Force a sync of the repository.
    pub fn sync(&mut self) -> Result<(), RociError> {
        info!("Forcing template repository sync");
        self.repo.sync()?;
        self.last_sync = Some(Instant::now());

        // Invalidate caches
        self.template_cache.clear();
        self.list_cache = None;

        Ok(())
    }

    /// List all available templates.
    pub fn list_templates(&mut self) -> Result<Vec<TemplateInfo>, RociError> {
        self.maybe_sync()?;

        // Check cache
        if let Some((ref list, cached_at)) = self.list_cache {
            if cached_at.elapsed() < self.cache_duration {
                debug!("Returning cached template list");
                return Ok(list.clone());
            }
        }

        // Fetch fresh list
        let list = self.repo.list_templates()?;
        self.list_cache = Some((list.clone(), Instant::now()));

        Ok(list)
    }

    /// Get a template by name and version.
    pub fn get_template(
        &mut self,
        name: &str,
        version: &str,
    ) -> Result<TemplateConfig, RociError> {
        self.maybe_sync()?;

        let cache_key = format!("{}:{}", name, version);

        // Check cache
        if let Some(cached) = self.template_cache.get(&cache_key) {
            if cached.cached_at.elapsed() < self.cache_duration {
                debug!("Returning cached template: {}", cache_key);
                return Ok(cached.config.clone());
            }
        }

        // Load and parse the template
        let content = self.repo.get_template(name, version)?;

        // Check for metadata file
        let template_path = self.repo.get_template_path(name);
        let config = if let Some(path) = template_path {
            let metadata_path = path.join("metadata.yml");
            if metadata_path.exists() {
                self.parser.parse_with_metadata(&content, &metadata_path, name, version)?
            } else {
                self.parser.parse(&content, name, version)?
            }
        } else {
            self.parser.parse(&content, name, version)?
        };

        // Cache the result
        self.template_cache.insert(
            cache_key,
            CachedTemplate {
                config: config.clone(),
                cached_at: Instant::now(),
            },
        );

        Ok(config)
    }

    /// Get the raw template content without parsing.
    pub fn get_raw_template(&mut self, name: &str, version: &str) -> Result<String, RociError> {
        self.maybe_sync()?;
        self.repo.get_template(name, version)
    }

    /// Render a template with variables.
    pub fn render_template(
        &mut self,
        name: &str,
        version: &str,
        variables: &HashMap<String, String>,
    ) -> Result<String, RociError> {
        let config = self.get_template(name, version)?;

        // Validate variables
        self.parser.validate_variables(&config, variables)?;

        // Render
        self.parser.render(&config.raw_content, variables)
    }

    /// Invalidate all caches.
    pub fn invalidate(&mut self) {
        info!("Invalidating template cache");
        self.template_cache.clear();
        self.list_cache = None;
    }

    /// Invalidate a specific template.
    pub fn invalidate_template(&mut self, name: &str, version: &str) {
        let cache_key = format!("{}:{}", name, version);
        self.template_cache.remove(&cache_key);
    }

    /// Get cache statistics.
    pub fn stats(&self) -> CacheStats {
        CacheStats {
            template_count: self.template_cache.len(),
            list_cached: self.list_cache.is_some(),
            last_sync: self.last_sync,
            cache_duration: self.cache_duration,
        }
    }

    /// Get the underlying repository.
    pub fn repository(&self) -> &TemplateRepository {
        &self.repo
    }
}

/// Statistics about the cache.
#[derive(Debug, Clone)]
pub struct CacheStats {
    /// Number of templates in cache.
    pub template_count: usize,
    /// Whether the template list is cached.
    pub list_cached: bool,
    /// When the last sync occurred.
    pub last_sync: Option<Instant>,
    /// Cache duration setting.
    pub cache_duration: Duration,
}

/// Thread-safe shared template cache.
pub struct SharedTemplateCache {
    inner: Arc<RwLock<TemplateCache>>,
}

impl SharedTemplateCache {
    /// Create a new shared cache.
    pub fn new(cache: TemplateCache) -> Self {
        Self {
            inner: Arc::new(RwLock::new(cache)),
        }
    }

    /// List all templates.
    pub async fn list_templates(&self) -> Result<Vec<TemplateInfo>, RociError> {
        let mut cache = self.inner.write().await;
        cache.list_templates()
    }

    /// Get a template.
    pub async fn get_template(
        &self,
        name: &str,
        version: &str,
    ) -> Result<TemplateConfig, RociError> {
        let mut cache = self.inner.write().await;
        cache.get_template(name, version)
    }

    /// Render a template.
    pub async fn render_template(
        &self,
        name: &str,
        version: &str,
        variables: &HashMap<String, String>,
    ) -> Result<String, RociError> {
        let mut cache = self.inner.write().await;
        cache.render_template(name, version, variables)
    }

    /// Force a sync.
    pub async fn sync(&self) -> Result<(), RociError> {
        let mut cache = self.inner.write().await;
        cache.sync()
    }

    /// Invalidate the cache.
    pub async fn invalidate(&self) {
        let mut cache = self.inner.write().await;
        cache.invalidate();
    }

    /// Get cache statistics.
    pub async fn stats(&self) -> CacheStats {
        let cache = self.inner.read().await;
        cache.stats()
    }
}

impl Clone for SharedTemplateCache {
    fn clone(&self) -> Self {
        Self {
            inner: Arc::clone(&self.inner),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tempfile::TempDir;

    fn create_test_repo() -> (TempDir, TemplateCache) {
        let temp_dir = TempDir::new().unwrap();

        // Create .git directory to simulate cloned repo
        fs::create_dir_all(temp_dir.path().join(".git")).unwrap();

        // Create a template
        let nginx_dir = temp_dir.path().join("nginx");
        fs::create_dir_all(&nginx_dir).unwrap();

        let template_content = r#"
services:
  web:
    image: nginx:${NGINX_VERSION:-latest}
    ports:
      - "${HTTP_PORT:-80}:80"
"#;
        fs::write(nginx_dir.join("compose.yml"), template_content).unwrap();

        let repo = TemplateRepository::new(
            "https://example.com/templates.git",
            temp_dir.path().to_path_buf(),
        );

        let cache = TemplateCache::new(repo).with_auto_sync(false);

        (temp_dir, cache)
    }

    #[test]
    fn test_cache_get_template() {
        let (_temp_dir, mut cache) = create_test_repo();

        let config = cache.get_template("nginx", "latest").unwrap();

        assert_eq!(config.name, "nginx");
        assert_eq!(config.version, "latest");
        assert!(!config.variables.is_empty());
    }

    #[test]
    fn test_cache_list_templates() {
        let (_temp_dir, mut cache) = create_test_repo();

        let templates = cache.list_templates().unwrap();

        assert_eq!(templates.len(), 1);
        assert_eq!(templates[0].name, "nginx");
    }

    #[test]
    fn test_cache_render_template() {
        let (_temp_dir, mut cache) = create_test_repo();

        let mut vars = HashMap::new();
        vars.insert("HTTP_PORT".to_string(), "8080".to_string());

        let rendered = cache.render_template("nginx", "latest", &vars).unwrap();

        assert!(rendered.contains("nginx:latest")); // Default used
        assert!(rendered.contains("8080:80")); // Custom port
    }

    #[test]
    fn test_cache_invalidate() {
        let (_temp_dir, mut cache) = create_test_repo();

        // Load template
        let _ = cache.get_template("nginx", "latest").unwrap();
        assert_eq!(cache.template_cache.len(), 1);

        // Invalidate
        cache.invalidate();
        assert_eq!(cache.template_cache.len(), 0);
    }

    #[test]
    fn test_cache_stats() {
        let (_temp_dir, mut cache) = create_test_repo();

        let _ = cache.list_templates().unwrap();
        let _ = cache.get_template("nginx", "latest").unwrap();

        let stats = cache.stats();

        assert_eq!(stats.template_count, 1);
        assert!(stats.list_cached);
    }
}
