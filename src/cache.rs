//! Slug cache abstraction and thread-safe in-memory TTL cache (`SPEC.md` Section 2).

use std::collections::HashMap;
use std::sync::RwLock;
use std::time::{Duration, Instant};

use crate::error::LinkError;
use crate::models::CachedLink;

/// Contract for caching resolved [`CachedLink`] entries by slug / tenant key.
pub trait LinkCache: Send + Sync {
    /// Retrieves a cached link entry if present and not expired.
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::Cache`] if the underlying cache backend fails.
    fn get(&self, key: &str) -> Result<Option<CachedLink>, LinkError>;

    /// Stores a [`CachedLink`] entry with the requested `ttl`.
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::Cache`] if the underlying cache backend fails.
    fn put(&self, key: &str, link: CachedLink, ttl: Duration) -> Result<(), LinkError>;

    /// Removes a cached entry by key (no-op if missing).
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::Cache`] if the underlying cache backend fails.
    fn forget(&self, key: &str) -> Result<(), LinkError>;
}

/// Builds the scoped cache key per `SPEC.md` Section 2:
/// `{prefix}{slug}` or `{prefix}{tenant_id}:{slug}` when `tenant_id` is non-empty.
#[must_use]
pub fn build_cache_key(prefix: &str, slug: &str, tenant_id: Option<&str>) -> String {
    match tenant_id.filter(|t| !t.is_empty()) {
        Some(tenant) => format!("{prefix}{tenant}:{slug}"),
        None => format!("{prefix}{slug}"),
    }
}

#[derive(Debug, Clone)]
struct CacheEntry {
    value: CachedLink,
    expires_at: Instant,
}

/// Thread-safe in-memory TTL cache backed by [`RwLock<HashMap<..>>`].
#[derive(Debug, Default)]
pub struct InMemoryLinkCache {
    entries: RwLock<HashMap<String, CacheEntry>>,
}

impl InMemoryLinkCache {
    /// Creates an empty in-memory cache.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl LinkCache for InMemoryLinkCache {
    fn get(&self, key: &str) -> Result<Option<CachedLink>, LinkError> {
        let now = Instant::now();
        let guard = self
            .entries
            .read()
            .map_err(|err| LinkError::Cache(format!("cache read lock poisoned: {err}")))?;

        let Some(entry) = guard.get(key) else {
            return Ok(None);
        };

        if entry.expires_at > now {
            return Ok(Some(entry.value.clone()));
        }

        drop(guard);
        let mut write_guard = self
            .entries
            .write()
            .map_err(|err| LinkError::Cache(format!("cache write lock poisoned: {err}")))?;
        if let Some(entry) = write_guard.get(key)
            && entry.expires_at <= now
        {
            write_guard.remove(key);
        }
        Ok(None)
    }

    fn put(&self, key: &str, link: CachedLink, ttl: Duration) -> Result<(), LinkError> {
        if ttl.is_zero() {
            return self.forget(key);
        }

        let entry = CacheEntry {
            value: link,
            expires_at: Instant::now() + ttl,
        };
        let mut guard = self
            .entries
            .write()
            .map_err(|err| LinkError::Cache(format!("cache write lock poisoned: {err}")))?;
        guard.insert(key.to_owned(), entry);
        Ok(())
    }

    fn forget(&self, key: &str) -> Result<(), LinkError> {
        let mut guard = self
            .entries
            .write()
            .map_err(|err| LinkError::Cache(format!("cache write lock poisoned: {err}")))?;
        guard.remove(key);
        Ok(())
    }
}

/// Disabled cache implementation that never stores entries.
#[derive(Debug, Default, Clone, Copy)]
pub struct NullLinkCache;

impl LinkCache for NullLinkCache {
    fn get(&self, _key: &str) -> Result<Option<CachedLink>, LinkError> {
        Ok(None)
    }

    fn put(&self, _key: &str, _link: CachedLink, _ttl: Duration) -> Result<(), LinkError> {
        Ok(())
    }

    fn forget(&self, _key: &str) -> Result<(), LinkError> {
        Ok(())
    }
}
