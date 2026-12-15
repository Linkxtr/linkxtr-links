//! Convenience re-exports for `use linkxtr_links::prelude::*;`.

pub use crate::analytics::LinkAnalytics;
#[cfg(feature = "axum")]
pub use crate::axum_adapter::{LinksRouterState, links_router};
pub use crate::cache::{InMemoryLinkCache, LinkCache, NullLinkCache, build_cache_key};
pub use crate::config::{
    CacheConfig, GeoConfig, GeoDriver, LinksConfig, PixelConfig, PrivacyConfig, TableNames,
    TenancyConfig, TrackingConfig,
};
pub use crate::detectors::{
    CloudflareGeoDetector, DeviceDetector, GeoDetector, LightweightAgentDetector,
    MaxMindGeoDetector, MaxMindReader, NullGeoDetector,
};
pub use crate::engine::{
    ClickContext, ClickWorker, LinkRedirectionEngine, PendingClick, ResolutionOutcome,
};
pub use crate::enums::{DeviceType, LinkStatus, PixelProvider, RedirectType};
pub use crate::error::LinkError;
#[cfg(feature = "laravel")]
pub use crate::laravel::LinksServiceProvider;
pub use crate::manager::LinkManager;
pub use crate::models::{
    CachedLink, CampaignFunnelSummary, ClientDeviceProfile, CountryLinkMatrixRow, DailyClicksPoint,
    GeoLocation, Link, LinkCampaign, LinkClick, LinkPixel, LinkUpdate, NewLink, NewLinkCampaign,
    NewLinkClick, NewLinkPixel, PixelPayload,
};
pub use crate::pixel::{
    PixelScriptRenderer, encode_js_hex, html_escape, render_password_challenge_html,
    render_pixel_bridge_html,
};
pub use crate::privacy::{
    DEFAULT_IP_HASH_SALT, extract_referrer_domain, hash_ip, is_qr_scan_query,
};
#[cfg(feature = "sqlite")]
pub use crate::store::SqliteLinkStore;
pub use crate::store::{
    AnalyticsFilter, InMemoryStore, LinkStore, SqlDialect, SqlParam, SqlQueryBuilder, SqlSchema,
    SqlStatement,
};
pub use crate::utm::merge_utm_params;
