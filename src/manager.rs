//! High-level [`LinkManager`] facade coordinating CRUD, URL generation, redirection, and analytics.

use std::sync::Arc;

use url::Url;

use crate::analytics::LinkAnalytics;
use crate::cache::{InMemoryLinkCache, LinkCache, NullLinkCache};
use crate::config::{GeoDriver, LinksConfig};
use crate::detectors::{
    CloudflareGeoDetector, DeviceDetector, GeoDetector, LightweightAgentDetector,
    MaxMindGeoDetector, NullGeoDetector,
};
use crate::engine::{ClickContext, LinkRedirectionEngine, PendingClick, ResolutionOutcome};
use crate::error::LinkError;
use crate::models::{
    Link, LinkCampaign, LinkPixel, LinkUpdate, NewLink, NewLinkCampaign, NewLinkPixel, PixelPayload,
};
use crate::pixel::PixelScriptRenderer;
use crate::store::LinkStore;

/// Headless entrypoint for creating/updating links, resolving redirects, and querying analytics.
#[derive(Clone)]
pub struct LinkManager {
    config: LinksConfig,
    store: Arc<dyn LinkStore>,
    engine: Arc<LinkRedirectionEngine>,
    analytics: LinkAnalytics,
    pixel_renderer: PixelScriptRenderer,
}

impl std::fmt::Debug for LinkManager {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinkManager")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

impl LinkManager {
    /// Builds a [`LinkManager`] using default detectors derived from `config`.
    #[must_use]
    pub fn from_config(config: LinksConfig, store: Arc<dyn LinkStore>) -> Self {
        let cache: Arc<dyn LinkCache> = if config.cache.enabled {
            Arc::new(InMemoryLinkCache::new())
        } else {
            Arc::new(NullLinkCache)
        };
        let geo: Arc<dyn GeoDetector> = match config.geo.driver {
            GeoDriver::Cloudflare => Arc::new(CloudflareGeoDetector),
            GeoDriver::MaxMind => Arc::new(MaxMindGeoDetector::new(
                config.geo.maxmind_database_path.clone(),
                None,
            )),
            GeoDriver::Null => Arc::new(NullGeoDetector),
        };
        let device: Arc<dyn DeviceDetector> = Arc::new(LightweightAgentDetector);

        Self::with_drivers(config, store, cache, geo, device)
    }

    /// Builds a [`LinkManager`] with custom cache, GeoIP, and device detector implementations.
    #[must_use]
    pub fn with_drivers(
        config: LinksConfig,
        store: Arc<dyn LinkStore>,
        cache: Arc<dyn LinkCache>,
        geo: Arc<dyn GeoDetector>,
        device: Arc<dyn DeviceDetector>,
    ) -> Self {
        let engine = Arc::new(LinkRedirectionEngine::new(
            config.clone(),
            Arc::clone(&store),
            cache,
            geo,
            device,
        ));
        let analytics = LinkAnalytics::new(Arc::clone(&store));
        Self {
            config,
            store,
            engine,
            analytics,
            pixel_renderer: PixelScriptRenderer,
        }
    }

    /// Creates a new campaign in the backing store.
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::InvalidSlug`], [`LinkError::DuplicateSlug`], or [`LinkError::Storage`].
    pub fn create_campaign(&self, input: NewLinkCampaign) -> Result<LinkCampaign, LinkError> {
        validate_slug(&input.slug)?;
        self.store.create_campaign(input)
    }

    /// Creates a new retargeting pixel in the backing store.
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::Storage`] if persistence fails.
    pub fn create_pixel(&self, input: NewLinkPixel) -> Result<LinkPixel, LinkError> {
        self.store.create_pixel(input)
    }

    /// Validates slug/URL, hashes any plaintext `password`, creates the link, and attaches pixels.
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::InvalidSlug`], [`LinkError::InvalidUrl`], [`LinkError::DuplicateSlug`],
    /// or [`LinkError::Storage`].
    pub fn create_link(&self, mut input: NewLink, pixel_ids: &[i64]) -> Result<Link, LinkError> {
        validate_slug(&input.slug)?;
        validate_destination_url(&input.destination_url)?;

        if let Some(plain) = input.password.take().filter(|p| !p.is_empty()) {
            input.password_hash = Some(LinkRedirectionEngine::hash_password(&plain)?);
        }

        self.store.create_link(input, pixel_ids)
    }

    /// Updates an existing link, hashes any new plaintext password, and invalidates cached entries.
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::NotFound`], [`LinkError::InvalidSlug`], [`LinkError::InvalidUrl`],
    /// [`LinkError::DuplicateSlug`], or [`LinkError::Storage`].
    pub fn update_link(
        &self,
        id: i64,
        mut update: LinkUpdate,
        pixel_ids: Option<&[i64]>,
    ) -> Result<Link, LinkError> {
        let existing = self
            .store
            .find_link_by_id(id)?
            .ok_or_else(|| LinkError::NotFound(format!("id:{id}")))?;

        if let Some(ref slug) = update.slug {
            validate_slug(slug)?;
        }
        if let Some(ref url) = update.destination_url {
            validate_destination_url(url)?;
        }

        if let Some(opt_plain) = update.password.take() {
            match opt_plain.filter(|p| !p.is_empty()) {
                Some(plain) => {
                    update.password_hash =
                        Some(Some(LinkRedirectionEngine::hash_password(&plain)?));
                }
                None => {
                    update.password_hash = Some(None);
                }
            }
        }

        let updated = self.store.update_link(id, update, pixel_ids)?;
        self.engine
            .forget_cached_slug(&existing.slug, existing.tenant_id.as_deref())?;
        if updated.slug != existing.slug {
            self.engine
                .forget_cached_slug(&updated.slug, updated.tenant_id.as_deref())?;
        }

        Ok(updated)
    }

    /// Soft-deletes a link and invalidates its cached slug entry.
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::Storage`] or [`LinkError::Cache`] on backend failure.
    pub fn delete_link(&self, id: i64) -> Result<bool, LinkError> {
        let existing = self.store.find_link_by_id(id)?;
        let deleted = self.store.soft_delete_link(id)?;
        if deleted && let Some(link) = existing {
            self.engine
                .forget_cached_slug(&link.slug, link.tenant_id.as_deref())?;
        }
        Ok(deleted)
    }

    /// Looks up an active (non-deleted) link by slug and optional tenant ID.
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::Storage`] on backend failure.
    pub fn find_by_slug(
        &self,
        slug: &str,
        tenant_id: Option<&str>,
    ) -> Result<Option<Link>, LinkError> {
        self.store.find_link_by_slug(slug, tenant_id)
    }

    /// Builds the public short URL for `slug` using `config.domain` and `config.prefix`.
    #[must_use]
    pub fn short_url(&self, slug: &str) -> String {
        let trimmed_prefix = self.config.prefix.trim_matches('/');
        let path = if trimmed_prefix.is_empty() {
            format!("/{slug}")
        } else {
            format!("/{trimmed_prefix}/{slug}")
        };

        match self
            .config
            .domain
            .as_deref()
            .map(str::trim)
            .filter(|d| !d.is_empty())
        {
            Some(domain) => {
                let clean = domain.trim_end_matches('/');
                if clean.starts_with("http://") || clean.starts_with("https://") {
                    format!("{clean}{path}")
                } else {
                    format!("https://{clean}{path}")
                }
            }
            None => path,
        }
    }

    /// Resolves `slug` into a [`ResolutionOutcome`] and optional [`PendingClick`].
    ///
    /// # Errors
    ///
    /// Returns [`LinkError`] for missing, expired, limit-reached, or storage errors.
    pub fn resolve(
        &self,
        slug: &str,
        tenant_id: Option<&str>,
        ctx: &ClickContext,
    ) -> Result<(ResolutionOutcome, Option<PendingClick>), LinkError> {
        self.engine.resolve_redirect(slug, tenant_id, ctx)
    }

    /// Renders retargeting pixel HTML snippets using `config.pixels.allow_custom_scripts` unless overridden.
    #[must_use]
    pub fn render_pixels(
        &self,
        pixels: &[PixelPayload],
        allow_custom_scripts: Option<bool>,
    ) -> String {
        let allow = allow_custom_scripts.unwrap_or(self.config.pixels.allow_custom_scripts);
        self.pixel_renderer.render_all(pixels, allow)
    }

    /// Returns the analytics facade.
    #[must_use]
    pub const fn analytics(&self) -> &LinkAnalytics {
        &self.analytics
    }

    /// Returns the shared redirection engine.
    #[must_use]
    pub fn redirection(&self) -> &Arc<LinkRedirectionEngine> {
        &self.engine
    }

    /// Returns the active [`LinksConfig`].
    #[must_use]
    pub const fn config(&self) -> &LinksConfig {
        &self.config
    }
}

fn validate_slug(slug: &str) -> Result<(), LinkError> {
    if slug.is_empty()
        || !slug
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
    {
        return Err(LinkError::InvalidSlug(slug.to_owned()));
    }
    Ok(())
}

fn validate_destination_url(raw: &str) -> Result<(), LinkError> {
    let parsed = Url::parse(raw).map_err(|_| LinkError::InvalidUrl(raw.to_owned()))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        return Err(LinkError::InvalidUrl(raw.to_owned()));
    }
    Ok(())
}
