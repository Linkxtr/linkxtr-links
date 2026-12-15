//! Configuration structs matching `laravel-links` (`config/laravel-links.php`) and `SPEC.md`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::enums::RedirectType;
use crate::error::LinkError;

/// Active GeoIP driver selection (`cloudflare`, `maxmind`, or `null`).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GeoDriver {
    /// Edge/CDN request header detection (`CF-IPCountry`, `CloudFront-Viewer-*`, `X-Country-Code`).
    #[default]
    Cloudflare,
    /// Local MaxMind `.mmdb` City database lookup.
    MaxMind,
    /// Disabled GeoIP detection (always returns `(None, None)`).
    Null,
}

impl std::str::FromStr for GeoDriver {
    type Err = LinkError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "cloudflare" => Ok(Self::Cloudflare),
            "maxmind" => Ok(Self::MaxMind),
            "null" | "none" => Ok(Self::Null),
            _ => Err(LinkError::InvalidEnum {
                kind: "GeoDriver",
                value: value.to_owned(),
            }),
        }
    }
}

/// Customizable database table names used by schema generation, stores, and analytics queries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TableNames {
    /// Campaigns table (default: `"link_campaigns"`).
    pub link_campaigns: String,
    /// Short links table (default: `"links"`).
    pub links: String,
    /// Retargeting pixels table (default: `"link_pixels"`).
    pub link_pixels: String,
    /// Link-to-pixel pivot table (default: `"link_pixel"`).
    pub link_pixel: String,
    /// Click events table (default: `"link_clicks"`).
    pub link_clicks: String,
}

impl Default for TableNames {
    fn default() -> Self {
        Self {
            link_campaigns: "link_campaigns".to_owned(),
            links: "links".to_owned(),
            link_pixels: "link_pixels".to_owned(),
            link_pixel: "link_pixel".to_owned(),
            link_clicks: "link_clicks".to_owned(),
        }
    }
}

/// Multi-tenancy and polymorphic owner configuration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TenancyConfig {
    /// Tenant identifier column name (default: `"tenant_id"`).
    pub column: String,
    /// Whether application-level polymorphic owner tracking is enabled.
    pub owner_enabled: bool,
}

impl Default for TenancyConfig {
    fn default() -> Self {
        Self {
            column: "tenant_id".to_owned(),
            owner_enabled: false,
        }
    }
}

/// GeoIP detection driver settings.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeoConfig {
    /// GeoIP driver (`cloudflare` default, `maxmind`, or `null`).
    pub driver: GeoDriver,
    /// Filesystem path to a MaxMind `.mmdb` City database when using `GeoDriver::MaxMind`.
    pub maxmind_database_path: Option<PathBuf>,
}

/// Retargeting pixel bridge rendering settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct PixelConfig {
    /// Interstitial redirect delay in milliseconds (default: `250`).
    pub delay_ms: u64,
    /// Opt-in gate required to render `PixelProvider::Custom` scripts (default: `false`).
    pub allow_custom_scripts: bool,
}

impl Default for PixelConfig {
    fn default() -> Self {
        Self {
            delay_ms: 250,
            allow_custom_scripts: false,
        }
    }
}

/// Cache-first slug lookup settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CacheConfig {
    /// Enables cache-first slug resolution (default: `true`).
    pub enabled: bool,
    /// Optional named cache store (e.g. `"redis"` in `laravel-rust`).
    pub store: Option<String>,
    /// Prefix prepended to cached slug keys (default: `"laravel-links:slug:"`).
    pub prefix: String,
    /// Cache entry TTL in seconds (default: `86400`).
    pub ttl_seconds: u64,
}

impl Default for CacheConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            store: None,
            prefix: "laravel-links:slug:".to_owned(),
            ttl_seconds: 86_400,
        }
    }
}

/// Privacy-preserving monthly rotating HMAC-SHA256 IP hashing settings.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PrivacyConfig {
    /// Base HMAC salt (falls back to `APP_KEY` or `"laravel-links-default-salt"` when empty).
    pub ip_hash_salt: Option<String>,
}

/// QR scan attribution query parameter settings (default `?src=qr`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TrackingConfig {
    /// Query parameter name checked for QR scan attribution (default: `"src"`).
    pub qr_query_param: String,
    /// Query parameter value marking a click as `is_qr_scan = true` (default: `"qr"`).
    pub qr_query_value: String,
}

impl Default for TrackingConfig {
    fn default() -> Self {
        Self {
            qr_query_param: "src".to_owned(),
            qr_query_value: "qr".to_owned(),
        }
    }
}

/// Top-level configuration for `linkxtr-links`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinksConfig {
    /// Auto-register `GET /{prefix}/{slug}` and `POST /{prefix}/{slug}/verify` (default: `true`).
    pub routes_enabled: bool,
    /// URL path prefix for public redirect routes (default: `"l"`).
    pub prefix: String,
    /// Optional dedicated short-link domain/subdomain (e.g. `"go.example.com"`).
    pub domain: Option<String>,
    /// Fallback redirect status code when creating links (default: `302`).
    pub default_redirect_type: RedirectType,
    /// Multi-tenancy and owner settings.
    pub tenancy: TenancyConfig,
    /// GeoIP settings.
    pub geo: GeoConfig,
    /// Pixel bridge settings.
    pub pixels: PixelConfig,
    /// Slug cache settings.
    pub cache: CacheConfig,
    /// IP hashing privacy settings.
    pub privacy: PrivacyConfig,
    /// QR attribution query settings.
    pub tracking: TrackingConfig,
    /// Table names used for schema generation and queries.
    pub table_names: TableNames,
}

impl Default for LinksConfig {
    fn default() -> Self {
        Self {
            routes_enabled: true,
            prefix: "l".to_owned(),
            domain: None,
            default_redirect_type: RedirectType::Found302,
            tenancy: TenancyConfig::default(),
            geo: GeoConfig::default(),
            pixels: PixelConfig::default(),
            cache: CacheConfig::default(),
            privacy: PrivacyConfig::default(),
            tracking: TrackingConfig::default(),
            table_names: TableNames::default(),
        }
    }
}
