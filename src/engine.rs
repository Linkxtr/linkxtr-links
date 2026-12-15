//! Core redirect resolution engine, password gate, pixel bridge dispatch, and async click worker.

use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use chrono::{DateTime, Utc};
use http::{HeaderMap, HeaderValue, StatusCode, header};

use crate::cache::{LinkCache, build_cache_key};
use crate::config::LinksConfig;
use crate::detectors::{DeviceDetector, GeoDetector};
use crate::enums::RedirectType;
use crate::error::LinkError;
use crate::models::{CachedLink, LinkClick, NewLinkClick};
use crate::pixel::{PixelScriptRenderer, render_password_challenge_html, render_pixel_bridge_html};
use crate::privacy::{extract_referrer_domain, hash_ip, is_qr_scan_query};
use crate::store::LinkStore;
use crate::utm::merge_utm_params;

/// Request metadata captured at redirect time (transient IP is hashed and never persisted).
#[derive(Debug, Clone)]
pub struct ClickContext {
    /// Transient client IP address (used only for HMAC hashing and optional MaxMind lookup).
    pub ip_address: Option<String>,
    /// HTTP request headers (used for GeoIP and `Referer`).
    pub headers: HeaderMap,
    /// Raw `User-Agent` header string.
    pub user_agent: Option<String>,
    /// Raw `Referer` header string.
    pub referrer: Option<String>,
    /// Raw URL query string without leading `?` (checked for `?src=qr`).
    pub query_string: Option<String>,
    /// Whether the session already passed the password challenge for this link UUID.
    pub is_session_authenticated: bool,
    /// Optional CSRF token embedded in rendered password challenge forms.
    pub csrf_token: Option<String>,
    /// Optional explicit timestamp (defaults to `Utc::now()`).
    pub timestamp: Option<DateTime<Utc>>,
}

impl Default for ClickContext {
    fn default() -> Self {
        Self {
            ip_address: None,
            headers: HeaderMap::new(),
            user_agent: None,
            referrer: None,
            query_string: None,
            is_session_authenticated: false,
            csrf_token: None,
            timestamp: None,
        }
    }
}

/// Deferred click ingestion payload processed asynchronously after redirect response creation.
#[derive(Debug, Clone)]
pub struct PendingClick {
    /// Target link primary key.
    pub link_id: i64,
    /// Target link slug (for cache invalidation when `max_clicks` is set).
    pub slug: String,
    /// Optional campaign ID.
    pub campaign_id: Option<i64>,
    /// Optional tenant ID.
    pub tenant_id: Option<String>,
    /// Optional click cap (triggers cache invalidation after persistence).
    pub max_clicks: Option<u64>,
    /// Privacy-preserving 64-char hex HMAC-SHA256 IP hash.
    pub ip_hash: String,
    /// Transient IP passed to [`GeoDetector`] and never written to `link_clicks`.
    pub ip_address: Option<String>,
    /// Raw `User-Agent`.
    pub user_agent: Option<String>,
    /// Request headers for GeoIP resolution.
    pub headers: HeaderMap,
    /// Raw `Referer` URL.
    pub referrer: Option<String>,
    /// Whether `?src=qr` matched.
    pub is_qr_scan: bool,
    /// Click UTC timestamp.
    pub clicked_at: DateTime<Utc>,
}

/// Outcome returned by [`LinkRedirectionEngine::resolve_redirect`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResolutionOutcome {
    /// Direct HTTP redirect (`301`, `302`, `307`, or `308`) with `Location` header.
    Redirect {
        /// HTTP redirect status code.
        status: RedirectType,
        /// Final destination URL with merged UTMs and preserved `#fragment`.
        location: String,
    },
    /// HTTP `200` HTML retargeting pixel bridge page.
    PixelBridge {
        /// HTTP status code (`200`).
        status: u16,
        /// Rendered XSS-safe HTML page.
        html: String,
        /// Final destination URL embedded in the bridge.
        destination_url: String,
    },
    /// HTTP `403` HTML password challenge page.
    PasswordChallenge {
        /// HTTP status code (`403`).
        status: u16,
        /// Short link slug.
        slug: String,
        /// Rendered challenge HTML form.
        html: String,
    },
}

impl ResolutionOutcome {
    /// Converts this outcome into a framework-agnostic [`http::Response<String>`].
    #[must_use]
    pub fn into_http_response(self) -> http::Response<String> {
        match self {
            Self::Redirect { status, location } => {
                let mut resp = http::Response::new(String::new());
                *resp.status_mut() =
                    StatusCode::from_u16(status.as_u16()).unwrap_or(StatusCode::FOUND);
                if let Ok(val) = HeaderValue::from_str(&location) {
                    resp.headers_mut().insert(header::LOCATION, val);
                }
                resp
            }
            Self::PixelBridge { status, html, .. }
            | Self::PasswordChallenge { status, html, .. } => {
                let mut resp = http::Response::new(html);
                *resp.status_mut() = StatusCode::from_u16(status).unwrap_or(StatusCode::OK);
                resp.headers_mut().insert(
                    header::CONTENT_TYPE,
                    HeaderValue::from_static("text/html; charset=utf-8"),
                );
                resp
            }
        }
    }
}

/// Asynchronous channel-backed click worker handle (`std::sync::mpsc` + dedicated worker thread).
#[derive(Debug)]
pub struct ClickWorker {
    tx: Option<mpsc::Sender<PendingClick>>,
    handle: Option<JoinHandle<()>>,
}

impl ClickWorker {
    /// Spawns a background worker thread that ingests queued [`PendingClick`] events via `engine`.
    #[must_use]
    pub fn spawn(engine: Arc<LinkRedirectionEngine>) -> Self {
        let (tx, rx) = mpsc::channel::<PendingClick>();
        let handle = thread::spawn(move || {
            while let Ok(pending) = rx.recv() {
                let _ = engine.ingest_click(&pending);
            }
        });
        Self {
            tx: Some(tx),
            handle: Some(handle),
        }
    }

    /// Enqueues a click event without blocking the redirect response path.
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::Storage`] if the worker channel has closed.
    pub fn dispatch(&self, pending: PendingClick) -> Result<(), LinkError> {
        let Some(tx) = self.tx.as_ref() else {
            return Err(LinkError::Storage(
                "click worker already shut down".to_owned(),
            ));
        };
        tx.send(pending)
            .map_err(|e| LinkError::Storage(format!("click worker channel closed: {e}")))
    }

    /// Flushes all pending click events and joins the background worker thread.
    pub fn shutdown(mut self) {
        self.tx.take();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for ClickWorker {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

/// Core redirect lifecycle engine coordinating cache lookup, validation, pixels, and click ingestion.
#[derive(Clone)]
pub struct LinkRedirectionEngine {
    config: LinksConfig,
    store: Arc<dyn LinkStore>,
    cache: Arc<dyn LinkCache>,
    geo: Arc<dyn GeoDetector>,
    device: Arc<dyn DeviceDetector>,
    pixel_renderer: PixelScriptRenderer,
}

impl std::fmt::Debug for LinkRedirectionEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LinkRedirectionEngine")
            .field("config", &self.config)
            .finish_non_exhaustive()
    }
}

impl LinkRedirectionEngine {
    /// Constructs a [`LinkRedirectionEngine`] from explicit infrastructure drivers.
    #[must_use]
    pub fn new(
        config: LinksConfig,
        store: Arc<dyn LinkStore>,
        cache: Arc<dyn LinkCache>,
        geo: Arc<dyn GeoDetector>,
        device: Arc<dyn DeviceDetector>,
    ) -> Self {
        Self {
            config,
            store,
            cache,
            geo,
            device,
            pixel_renderer: PixelScriptRenderer,
        }
    }

    /// Resolves a short link by `slug` (cache-first when `config.cache.enabled` is `true`).
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::NotFound`] if missing, or [`LinkError::Storage`]/[`LinkError::Cache`] on I/O errors.
    pub fn resolve_by_slug(
        &self,
        slug: &str,
        tenant_id: Option<&str>,
    ) -> Result<CachedLink, LinkError> {
        let key = build_cache_key(&self.config.cache.prefix, slug, tenant_id);
        if self.config.cache.enabled
            && let Some(cached) = self.cache.get(&key)?
        {
            return Ok(cached);
        }

        let link = self
            .store
            .find_link_by_slug(slug, tenant_id)?
            .ok_or_else(|| LinkError::NotFound(slug.to_owned()))?;
        let pixels = self.store.find_active_pixels_for_link(link.id)?;
        let cached = link.to_cached_link(&pixels);

        if self.config.cache.enabled && self.config.cache.ttl_seconds > 0 {
            self.cache.put(
                &key,
                cached.clone(),
                Duration::from_secs(self.config.cache.ttl_seconds),
            )?;
        }

        Ok(cached)
    }

    /// Validates lifecycle state, expiry, max clicks, and password protection, returning the
    /// merged destination URL.
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::Expired`], [`LinkError::LimitReached`], or [`LinkError::PasswordRequired`].
    pub fn resolve_destination_url(
        &self,
        link: &CachedLink,
        ctx: &ClickContext,
    ) -> Result<String, LinkError> {
        let now_ts = ctx.timestamp.unwrap_or_else(Utc::now).timestamp();
        if !link.is_active() || link.is_expired_at(now_ts) {
            return Err(LinkError::Expired);
        }

        if link.is_limit_reached() {
            return Err(LinkError::LimitReached);
        }

        if link.is_password_protected() && !ctx.is_session_authenticated {
            return Err(LinkError::PasswordRequired);
        }

        Ok(merge_utm_params(
            &link.destination_url,
            link.utm_params.as_ref(),
        ))
    }

    /// Resolves the full redirect lifecycle for `slug`, returning either a [`ResolutionOutcome`] and
    /// optional [`PendingClick`] (absent when rendering a password challenge).
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::NotFound`], [`LinkError::Expired`], [`LinkError::LimitReached`], or storage errors.
    pub fn resolve_redirect(
        &self,
        slug: &str,
        tenant_id: Option<&str>,
        ctx: &ClickContext,
    ) -> Result<(ResolutionOutcome, Option<PendingClick>), LinkError> {
        let cached = self.resolve_by_slug(slug, tenant_id)?;
        self.resolve_cached_redirect(&cached, ctx)
    }

    /// Resolves the full redirect lifecycle from an already-fetched [`CachedLink`].
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::Expired`], [`LinkError::LimitReached`], or storage/cache errors.
    pub fn resolve_cached_redirect(
        &self,
        cached: &CachedLink,
        ctx: &ClickContext,
    ) -> Result<(ResolutionOutcome, Option<PendingClick>), LinkError> {
        let destination_url = match self.resolve_destination_url(cached, ctx) {
            Ok(url) => url,
            Err(LinkError::PasswordRequired) => {
                let action_url = self.verify_action_url(&cached.slug);
                let html = render_password_challenge_html(
                    &cached.slug,
                    &action_url,
                    None,
                    ctx.csrf_token.as_deref(),
                );
                return Ok((
                    ResolutionOutcome::PasswordChallenge {
                        status: 403,
                        slug: cached.slug.clone(),
                        html,
                    },
                    None,
                ));
            }
            Err(err) => return Err(err),
        };

        let pending = self.build_pending_click(cached, ctx);
        let outcome = self.build_success_outcome(cached, destination_url);
        Ok((outcome, Some(pending)))
    }

    /// Verifies a plaintext password submission against `cached` and returns the outcome or `403` HTML.
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::NotFound`], [`LinkError::Expired`], [`LinkError::LimitReached`], or
    /// [`LinkError::InvalidPassword`].
    pub fn verify_password_for_slug(
        &self,
        slug: &str,
        tenant_id: Option<&str>,
        plain_password: &str,
    ) -> Result<CachedLink, LinkError> {
        let cached = self.resolve_by_slug(slug, tenant_id)?;
        if !cached.is_active() || cached.is_expired() {
            return Err(LinkError::Expired);
        }
        if cached.is_limit_reached() {
            return Err(LinkError::LimitReached);
        }
        if !self.verify_password(&cached, plain_password) {
            return Err(LinkError::InvalidPassword);
        }
        Ok(cached)
    }

    /// Verifies `plain_password` against `link.password_hash` using bcrypt.
    #[must_use]
    pub fn verify_password(&self, link: &CachedLink, plain_password: &str) -> bool {
        let Some(hash) = link.password_hash.as_deref().filter(|h| !h.is_empty()) else {
            return false;
        };
        bcrypt::verify(plain_password, hash).unwrap_or(false)
    }

    /// Hashes a plaintext password using bcrypt (`DEFAULT_COST`).
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::Config`] if bcrypt hashing fails.
    pub fn hash_password(plain_password: &str) -> Result<String, LinkError> {
        bcrypt::hash(plain_password, bcrypt::DEFAULT_COST)
            .map_err(|e| LinkError::Config(format!("password hashing failed: {e}")))
    }

    /// Returns the session authorization key (`laravel_links_auth_{uuid}`) per `SPEC.md`.
    #[must_use]
    pub fn password_session_key(&self, uuid: &str) -> String {
        format!("laravel_links_auth_{uuid}")
    }

    /// Returns `true` when the request query string carries the configured QR attribution parameter.
    #[must_use]
    pub fn is_qr_scan(&self, query_string: Option<&str>) -> bool {
        is_qr_scan_query(
            query_string,
            &self.config.tracking.qr_query_param,
            &self.config.tracking.qr_query_value,
        )
    }

    /// Persists a [`PendingClick`], atomically increments `links.clicks_count`, and invalidates the
    /// cached slug when `max_clicks` is configured.
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::Storage`] or [`LinkError::Cache`] on backend failure.
    pub fn ingest_click(&self, pending: &PendingClick) -> Result<LinkClick, LinkError> {
        let geo = self
            .geo
            .detect(&pending.headers, pending.ip_address.as_deref());
        let device = self
            .device
            .detect(pending.user_agent.as_deref().unwrap_or(""));
        let referrer_domain = extract_referrer_domain(pending.referrer.as_deref());

        let persisted = self.store.record_click(NewLinkClick {
            link_id: pending.link_id,
            campaign_id: pending.campaign_id,
            tenant_id: pending.tenant_id.clone(),
            ip_hash: pending.ip_hash.clone(),
            country_code: geo.country_code,
            city: geo.city,
            device_type: device.device_type,
            os: device.os,
            browser: device.browser,
            referrer_domain,
            referrer_url: pending.referrer.clone(),
            is_robot: device.is_robot,
            is_qr_scan: pending.is_qr_scan,
            created_at: pending.clicked_at,
        })?;

        if pending.max_clicks.is_some() {
            self.forget_cached_slug(&pending.slug, pending.tenant_id.as_deref())?;
        }

        Ok(persisted)
    }

    /// Evicts both unscoped and tenant-scoped cache entries for `slug`.
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::Cache`] if cache eviction fails.
    pub fn forget_cached_slug(&self, slug: &str, tenant_id: Option<&str>) -> Result<(), LinkError> {
        let unscoped = build_cache_key(&self.config.cache.prefix, slug, None);
        self.cache.forget(&unscoped)?;

        let scoped = build_cache_key(&self.config.cache.prefix, slug, tenant_id);
        if scoped != unscoped {
            self.cache.forget(&scoped)?;
        }
        Ok(())
    }

    /// Returns the `POST /{prefix}/{slug}/verify` action URL path.
    #[must_use]
    pub fn verify_action_url(&self, slug: &str) -> String {
        let trimmed = self.config.prefix.trim_matches('/');
        if trimmed.is_empty() {
            format!("/{slug}/verify")
        } else {
            format!("/{trimmed}/{slug}/verify")
        }
    }

    /// Returns a reference to the engine configuration.
    #[must_use]
    pub const fn config(&self) -> &LinksConfig {
        &self.config
    }

    fn build_pending_click(&self, cached: &CachedLink, ctx: &ClickContext) -> PendingClick {
        let now = ctx.timestamp.unwrap_or_else(Utc::now);
        let client_ip = ctx.ip_address.as_deref().unwrap_or("127.0.0.1");
        let ip_hash = hash_ip(client_ip, self.config.privacy.ip_hash_salt.as_deref(), now);

        PendingClick {
            link_id: cached.id,
            slug: cached.slug.clone(),
            campaign_id: cached.campaign_id,
            tenant_id: cached.tenant_id.clone(),
            max_clicks: cached.max_clicks,
            ip_hash,
            ip_address: ctx.ip_address.clone(),
            user_agent: ctx.user_agent.clone(),
            headers: ctx.headers.clone(),
            referrer: ctx.referrer.clone(),
            is_qr_scan: self.is_qr_scan(ctx.query_string.as_deref()),
            clicked_at: now,
        }
    }

    fn build_success_outcome(
        &self,
        cached: &CachedLink,
        destination_url: String,
    ) -> ResolutionOutcome {
        if cached.has_pixels() {
            let pixels_html = self
                .pixel_renderer
                .render_all(&cached.pixels, self.config.pixels.allow_custom_scripts);
            if !pixels_html.is_empty() {
                let html = render_pixel_bridge_html(
                    &destination_url,
                    &pixels_html,
                    self.config.pixels.delay_ms,
                );
                return ResolutionOutcome::PixelBridge {
                    status: 200,
                    html,
                    destination_url,
                };
            }
        }

        ResolutionOutcome::Redirect {
            status: cached.redirect_type,
            location: destination_url,
        }
    }
}
