//! Cross-runtime DTOs (`CachedLink`, `GeoLocation`, `ClientDeviceProfile`, `PixelPayload`, and
//! analytics aggregation shapes).

use std::collections::BTreeMap;

use chrono::Utc;
use serde::{Deserialize, Serialize};

use crate::enums::{DeviceType, LinkStatus, PixelProvider, RedirectType};

/// Lightweight GeoIP lookup result produced by [`crate::detectors::GeoDetector`].
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeoLocation {
    /// Uppercase ISO 3166-1 alpha-2 country code (e.g. `"US"`, `"EG"`).
    pub country_code: Option<String>,
    /// City name (trimmed and capped at 100 characters).
    pub city: Option<String>,
}

impl GeoLocation {
    /// Returns an empty `(None, None)` location.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            country_code: None,
            city: None,
        }
    }
}

/// Device, operating system, browser, and bot classification for a click.
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientDeviceProfile {
    /// Classified device category.
    pub device_type: DeviceType,
    /// Detected operating system name, if recognized.
    pub os: Option<String>,
    /// Detected browser name, if recognized.
    pub browser: Option<String>,
    /// `true` when matched as a crawler, preview fetcher, or CLI HTTP client.
    pub is_robot: bool,
}

/// Minimal retargeting pixel payload cached alongside a short link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PixelPayload {
    /// Pixel provider (`meta`, `tiktok`, `ga4`, `snapchat`, or `custom`).
    pub provider: PixelProvider,
    /// Provider-specific pixel or measurement ID.
    pub pixel_id: String,
    /// Optional inline script for `PixelProvider::Custom` (gated by `allow_custom_scripts`).
    pub custom_script: Option<String>,
}

/// Cacheable short-link projection used during hot-path redirect resolution.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CachedLink {
    /// Numeric database primary key.
    pub id: i64,
    /// Stable UUID used for password session keys (`laravel_links_auth_{uuid}`).
    pub uuid: String,
    /// Short slug (case-sensitive).
    pub slug: String,
    /// Raw destination URL prior to UTM merging.
    pub destination_url: String,
    /// Optional UTM query parameter overrides.
    pub utm_params: Option<BTreeMap<String, Option<String>>>,
    /// Current lifecycle status.
    pub status: LinkStatus,
    /// HTTP redirect status code (`301`, `302`, `307`, `308`).
    pub redirect_type: RedirectType,
    /// Optional UTC expiry timestamp (Unix seconds).
    pub expires_at_timestamp: Option<i64>,
    /// Optional maximum allowed clicks before returning `410`.
    pub max_clicks: Option<u64>,
    /// Current persisted click count.
    pub clicks_count: u64,
    /// Optional bcrypt/argon2 password hash.
    pub password_hash: Option<String>,
    /// Optional parent campaign ID.
    pub campaign_id: Option<i64>,
    /// Optional tenant scope identifier.
    pub tenant_id: Option<String>,
    /// Active pixels attached to this link.
    pub pixels: Vec<PixelPayload>,
}

impl CachedLink {
    /// Returns `true` if `status == LinkStatus::Active`.
    #[must_use]
    pub const fn is_active(&self) -> bool {
        matches!(self.status, LinkStatus::Active)
    }

    /// Returns `true` if `expires_at_timestamp <= current_unix_timestamp`.
    #[must_use]
    pub const fn is_expired_at(&self, now_unix: i64) -> bool {
        match self.expires_at_timestamp {
            Some(expires_at) => expires_at <= now_unix,
            None => false,
        }
    }

    /// Returns `true` if `expires_at_timestamp` is at or before `Utc::now()`.
    #[must_use]
    pub fn is_expired(&self) -> bool {
        self.is_expired_at(Utc::now().timestamp())
    }

    /// Returns `true` if `max_clicks` is set and `clicks_count >= max_clicks`.
    #[must_use]
    pub const fn is_limit_reached(&self) -> bool {
        match self.max_clicks {
            Some(max) => self.clicks_count >= max,
            None => false,
        }
    }

    /// Returns `true` when the link requires a password challenge.
    #[must_use]
    pub fn is_password_protected(&self) -> bool {
        self.password_hash
            .as_deref()
            .is_some_and(|hash| !hash.is_empty())
    }

    /// Returns `true` when one or more active pixels are attached.
    #[must_use]
    pub const fn has_pixels(&self) -> bool {
        !self.pixels.is_empty()
    }
}

/// Daily aggregated click metrics (`clicks_per_day`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyClicksPoint {
    /// UTC calendar date formatted as `YYYY-MM-DD`.
    pub date: String,
    /// Total clicks recorded on this date.
    pub total_clicks: u64,
    /// Distinct `ip_hash` count on this date.
    pub unique_visitors: u64,
    /// Number of clicks marked with `is_qr_scan = true`.
    pub qr_scans: u64,
}

/// Country-by-link matrix row (`country_by_link_matrix`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CountryLinkMatrixRow {
    /// Two-letter uppercase country code, or `"UNKNOWN"` when missing.
    pub country_code: String,
    /// Link ID.
    pub link_id: i64,
    /// Link slug.
    pub slug: String,
    /// Total clicks for `(country_code, link_id)`.
    pub total_clicks: u64,
    /// Distinct `ip_hash` count for `(country_code, link_id)`.
    pub unique_visitors: u64,
}

/// Campaign-level funnel comparison row (`campaign_funnel_comparison`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CampaignFunnelSummary {
    /// Campaign primary key.
    pub campaign_id: i64,
    /// Campaign display name.
    pub campaign_name: String,
    /// Campaign unique slug.
    pub campaign_slug: String,
    /// Total non-deleted links belonging to the campaign.
    pub total_links: u64,
    /// Total clicks recorded in the queried range.
    pub total_clicks: u64,
    /// Distinct `ip_hash` count in the queried range.
    pub unique_visitors: u64,
    /// Number of QR scan clicks (`is_qr_scan = true`).
    pub qr_scans: u64,
    /// Number of non-bot clicks (`is_robot = false`).
    pub human_clicks: u64,
    /// Number of bot/crawler clicks (`is_robot = true`).
    pub bot_clicks: u64,
}
