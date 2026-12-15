//! Persistent domain entities and creation/update inputs matching `SPEC.md` Section 1.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::enums::{DeviceType, LinkStatus, PixelProvider, RedirectType};
use crate::models::dtos::{CachedLink, PixelPayload};

/// Persisted marketing campaign grouping trackable short links.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkCampaign {
    /// Auto-increment primary key.
    pub id: i64,
    /// Stable UUID string.
    pub uuid: String,
    /// Optional multi-tenant scope ID.
    pub tenant_id: Option<String>,
    /// Optional polymorphic owner type.
    pub owner_type: Option<String>,
    /// Optional polymorphic owner ID.
    pub owner_id: Option<String>,
    /// Human-readable campaign name.
    pub name: String,
    /// Unique campaign slug.
    pub slug: String,
    /// Optional campaign description.
    pub description: Option<String>,
    /// Default `utm_source`.
    pub utm_source: Option<String>,
    /// Default `utm_medium`.
    pub utm_medium: Option<String>,
    /// Default `utm_campaign`.
    pub utm_campaign: Option<String>,
    /// Whether the campaign is active.
    pub is_active: bool,
    /// Optional scheduled start time.
    pub starts_at: Option<DateTime<Utc>>,
    /// Optional scheduled end time.
    pub ends_at: Option<DateTime<Utc>>,
    /// Creation timestamp.
    pub created_at: DateTime<Utc>,
    /// Last update timestamp.
    pub updated_at: DateTime<Utc>,
    /// Soft-delete timestamp.
    pub deleted_at: Option<DateTime<Utc>>,
}

/// Input payload for creating a [`LinkCampaign`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewLinkCampaign {
    /// Optional tenant scope.
    pub tenant_id: Option<String>,
    /// Optional polymorphic owner type.
    pub owner_type: Option<String>,
    /// Optional polymorphic owner ID.
    pub owner_id: Option<String>,
    /// Campaign display name.
    pub name: String,
    /// Unique campaign slug.
    pub slug: String,
    /// Optional description.
    pub description: Option<String>,
    /// Optional `utm_source`.
    pub utm_source: Option<String>,
    /// Optional `utm_medium`.
    pub utm_medium: Option<String>,
    /// Optional `utm_campaign`.
    pub utm_campaign: Option<String>,
    /// Active flag (default `true`).
    pub is_active: bool,
    /// Optional start time.
    pub starts_at: Option<DateTime<Utc>>,
    /// Optional end time.
    pub ends_at: Option<DateTime<Utc>>,
}

impl NewLinkCampaign {
    /// Creates a new active campaign input with the required `name` and `slug`.
    #[must_use]
    pub fn new(name: impl Into<String>, slug: impl Into<String>) -> Self {
        Self {
            tenant_id: None,
            owner_type: None,
            owner_id: None,
            name: name.into(),
            slug: slug.into(),
            description: None,
            utm_source: None,
            utm_medium: None,
            utm_campaign: None,
            is_active: true,
            starts_at: None,
            ends_at: None,
        }
    }
}

/// Persisted short link entity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Link {
    /// Auto-increment primary key.
    pub id: i64,
    /// Stable UUID string.
    pub uuid: String,
    /// Optional tenant scope ID.
    pub tenant_id: Option<String>,
    /// Optional polymorphic owner type.
    pub owner_type: Option<String>,
    /// Optional polymorphic owner ID.
    pub owner_id: Option<String>,
    /// Optional parent campaign ID.
    pub campaign_id: Option<i64>,
    /// Case-sensitive unique slug.
    pub slug: String,
    /// Destination URL.
    pub destination_url: String,
    /// Optional link title.
    pub title: Option<String>,
    /// Optional UTM parameter overrides.
    pub utm_params: Option<BTreeMap<String, Option<String>>>,
    /// Current lifecycle status.
    pub status: LinkStatus,
    /// HTTP redirect status code (`301`, `302`, `307`, `308`).
    pub redirect_type: RedirectType,
    /// Optional expiration timestamp.
    pub expires_at: Option<DateTime<Utc>>,
    /// Optional maximum clicks cap.
    pub max_clicks: Option<u64>,
    /// Total persisted click count.
    pub clicks_count: u64,
    /// Optional password hash (bcrypt / argon2id).
    pub password_hash: Option<String>,
    /// Optional QR styling metadata JSON.
    pub qr_options: Option<serde_json::Value>,
    /// Optional creator user ID.
    pub created_by: Option<u64>,
    /// Creation timestamp.
    pub created_at: DateTime<Utc>,
    /// Last update timestamp.
    pub updated_at: DateTime<Utc>,
    /// Soft-delete timestamp.
    pub deleted_at: Option<DateTime<Utc>>,
}

impl Link {
    /// Converts this persisted [`Link`] and its active [`LinkPixel`] records into a [`CachedLink`].
    #[must_use]
    pub fn to_cached_link(&self, pixels: &[LinkPixel]) -> CachedLink {
        let active_pixels = pixels
            .iter()
            .filter(|pixel| pixel.is_active && pixel.deleted_at.is_none())
            .map(LinkPixel::to_payload)
            .collect();

        CachedLink {
            id: self.id,
            uuid: self.uuid.clone(),
            slug: self.slug.clone(),
            destination_url: self.destination_url.clone(),
            utm_params: self.utm_params.clone(),
            status: self.status,
            redirect_type: self.redirect_type,
            expires_at_timestamp: self.expires_at.map(|dt| dt.timestamp()),
            max_clicks: self.max_clicks,
            clicks_count: self.clicks_count,
            password_hash: self.password_hash.clone(),
            campaign_id: self.campaign_id,
            tenant_id: self.tenant_id.clone(),
            pixels: active_pixels,
        }
    }
}

/// Input payload for creating a [`Link`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewLink {
    /// Optional tenant scope ID.
    pub tenant_id: Option<String>,
    /// Optional polymorphic owner type.
    pub owner_type: Option<String>,
    /// Optional polymorphic owner ID.
    pub owner_id: Option<String>,
    /// Optional parent campaign ID.
    pub campaign_id: Option<i64>,
    /// Unique short slug.
    pub slug: String,
    /// Target destination URL.
    pub destination_url: String,
    /// Optional link title.
    pub title: Option<String>,
    /// Optional UTM parameters.
    pub utm_params: Option<BTreeMap<String, Option<String>>>,
    /// Initial lifecycle status (default: [`LinkStatus::Active`]).
    pub status: LinkStatus,
    /// Redirect HTTP code (default: [`RedirectType::Found302`]).
    pub redirect_type: RedirectType,
    /// Optional expiration timestamp.
    pub expires_at: Option<DateTime<Utc>>,
    /// Optional maximum clicks cap.
    pub max_clicks: Option<u64>,
    /// Optional plaintext password (hashed by [`crate::manager::LinkManager`] before storage).
    pub password: Option<String>,
    /// Optional pre-computed password hash.
    pub password_hash: Option<String>,
    /// Optional QR metadata JSON.
    pub qr_options: Option<serde_json::Value>,
    /// Optional creator ID.
    pub created_by: Option<u64>,
}

impl NewLink {
    /// Creates a minimal active [`NewLink`] with `Found302` redirect type.
    #[must_use]
    pub fn new(slug: impl Into<String>, destination_url: impl Into<String>) -> Self {
        Self {
            tenant_id: None,
            owner_type: None,
            owner_id: None,
            campaign_id: None,
            slug: slug.into(),
            destination_url: destination_url.into(),
            title: None,
            utm_params: None,
            status: LinkStatus::Active,
            redirect_type: RedirectType::Found302,
            expires_at: None,
            max_clicks: None,
            password: None,
            password_hash: None,
            qr_options: None,
            created_by: None,
        }
    }
}

/// Partial update payload for an existing [`Link`].
#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkUpdate {
    /// Updated campaign association (`Some(None)` clears it).
    pub campaign_id: Option<Option<i64>>,
    /// Updated slug.
    pub slug: Option<String>,
    /// Updated destination URL.
    pub destination_url: Option<String>,
    /// Updated title (`Some(None)` clears it).
    pub title: Option<Option<String>>,
    /// Updated UTM parameters (`Some(None)` clears them).
    pub utm_params: Option<Option<BTreeMap<String, Option<String>>>>,
    /// Updated status.
    pub status: Option<LinkStatus>,
    /// Updated redirect type.
    pub redirect_type: Option<RedirectType>,
    /// Updated expiry (`Some(None)` clears it).
    pub expires_at: Option<Option<DateTime<Utc>>>,
    /// Updated max clicks (`Some(None)` clears it).
    pub max_clicks: Option<Option<u64>>,
    /// New plaintext password (`Some(None)` clears password protection).
    pub password: Option<Option<String>>,
    /// Pre-hashed password (`Some(None)` clears password protection).
    pub password_hash: Option<Option<String>>,
    /// Updated QR metadata JSON (`Some(None)` clears it).
    pub qr_options: Option<Option<serde_json::Value>>,
}

/// Persisted retargeting pixel definition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkPixel {
    /// Auto-increment primary key.
    pub id: i64,
    /// Stable UUID string.
    pub uuid: String,
    /// Optional tenant scope ID.
    pub tenant_id: Option<String>,
    /// Optional polymorphic owner type.
    pub owner_type: Option<String>,
    /// Optional polymorphic owner ID.
    pub owner_id: Option<String>,
    /// Human-readable pixel label.
    pub name: String,
    /// Pixel provider.
    pub provider: PixelProvider,
    /// Provider-specific pixel or measurement ID.
    pub pixel_id: String,
    /// Optional inline custom HTML/script (for `PixelProvider::Custom`).
    pub custom_script: Option<String>,
    /// Whether this pixel fires on redirects.
    pub is_active: bool,
    /// Creation timestamp.
    pub created_at: DateTime<Utc>,
    /// Last update timestamp.
    pub updated_at: DateTime<Utc>,
    /// Soft-delete timestamp.
    pub deleted_at: Option<DateTime<Utc>>,
}

impl LinkPixel {
    /// Converts this pixel entity into a cacheable [`PixelPayload`].
    #[must_use]
    pub fn to_payload(&self) -> PixelPayload {
        PixelPayload {
            provider: self.provider,
            pixel_id: self.pixel_id.clone(),
            custom_script: self.custom_script.clone(),
        }
    }
}

/// Input payload for creating a [`LinkPixel`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewLinkPixel {
    /// Optional tenant scope ID.
    pub tenant_id: Option<String>,
    /// Optional polymorphic owner type.
    pub owner_type: Option<String>,
    /// Optional polymorphic owner ID.
    pub owner_id: Option<String>,
    /// Pixel label.
    pub name: String,
    /// Pixel provider.
    pub provider: PixelProvider,
    /// Provider pixel ID.
    pub pixel_id: String,
    /// Optional custom script body.
    pub custom_script: Option<String>,
    /// Whether the pixel is active (default: `true`).
    pub is_active: bool,
}

impl NewLinkPixel {
    /// Creates an active [`NewLinkPixel`] input.
    #[must_use]
    pub fn new(
        name: impl Into<String>,
        provider: PixelProvider,
        pixel_id: impl Into<String>,
    ) -> Self {
        Self {
            tenant_id: None,
            owner_type: None,
            owner_id: None,
            name: name.into(),
            provider,
            pixel_id: pixel_id.into(),
            custom_script: None,
            is_active: true,
        }
    }
}

/// Persisted privacy-first click event (`link_clicks` table — never stores raw client IP).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LinkClick {
    /// Auto-increment primary key.
    pub id: i64,
    /// Short link foreign key.
    pub link_id: i64,
    /// Optional campaign foreign key.
    pub campaign_id: Option<i64>,
    /// Optional tenant scope ID.
    pub tenant_id: Option<String>,
    /// 64-character lowercase hex monthly rotating HMAC-SHA256 hash of client IP.
    pub ip_hash: String,
    /// Two-letter uppercase ISO country code, if detected.
    pub country_code: Option<String>,
    /// Detected city name (max 100 chars).
    pub city: Option<String>,
    /// Classified device type.
    pub device_type: DeviceType,
    /// Operating system name, if detected.
    pub os: Option<String>,
    /// Browser name, if detected.
    pub browser: Option<String>,
    /// Lowercased hostname extracted from `Referer`.
    pub referrer_domain: Option<String>,
    /// Full `Referer` header URL.
    pub referrer_url: Option<String>,
    /// `true` when matched as a bot/crawler.
    pub is_robot: bool,
    /// `true` when matched by QR attribution query parameter (`?src=qr`).
    pub is_qr_scan: bool,
    /// UTC timestamp when the click occurred.
    pub created_at: DateTime<Utc>,
}

/// Input payload for persisting a click event into [`crate::store::LinkStore`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NewLinkClick {
    /// Short link ID.
    pub link_id: i64,
    /// Optional campaign ID.
    pub campaign_id: Option<i64>,
    /// Optional tenant scope ID.
    pub tenant_id: Option<String>,
    /// 64-char hex HMAC-SHA256 IP hash.
    pub ip_hash: String,
    /// Optional two-letter country code.
    pub country_code: Option<String>,
    /// Optional city name.
    pub city: Option<String>,
    /// Classified device type.
    pub device_type: DeviceType,
    /// Optional OS name.
    pub os: Option<String>,
    /// Optional browser name.
    pub browser: Option<String>,
    /// Optional lowercased referrer host.
    pub referrer_domain: Option<String>,
    /// Optional full referrer URL.
    pub referrer_url: Option<String>,
    /// Bot flag.
    pub is_robot: bool,
    /// QR scan flag.
    pub is_qr_scan: bool,
    /// Click timestamp.
    pub created_at: DateTime<Utc>,
}
