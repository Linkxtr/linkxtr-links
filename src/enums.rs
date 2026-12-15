//! Domain enums matching the shared Linkxtr `SPEC.md` behavioral specification.

use std::fmt;
use std::str::FromStr;

use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::error::LinkError;

/// Lifecycle state of a short link (`active`, `paused`, or `archived`).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LinkStatus {
    /// Link resolves normally (default).
    #[default]
    Active,
    /// Link is temporarily disabled (returns HTTP `410`).
    Paused,
    /// Link is permanently archived (returns HTTP `410`).
    Archived,
}

impl LinkStatus {
    /// Returns the lowercase wire/database string value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Paused => "paused",
            Self::Archived => "archived",
        }
    }
}

impl fmt::Display for LinkStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for LinkStatus {
    type Err = LinkError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "active" => Ok(Self::Active),
            "paused" => Ok(Self::Paused),
            "archived" => Ok(Self::Archived),
            _ => Err(LinkError::InvalidEnum {
                kind: "LinkStatus",
                value: value.to_owned(),
            }),
        }
    }
}

/// Supported HTTP redirect status codes (`301`, `302`, `307`, `308`).
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum RedirectType {
    /// `301 Moved Permanently`.
    Permanent301 = 301,
    /// `302 Found` (default).
    #[default]
    Found302 = 302,
    /// `307 Temporary Redirect`.
    Temporary307 = 307,
    /// `308 Permanent Redirect`.
    Permanent308 = 308,
}

impl RedirectType {
    /// Returns the numeric HTTP status code (`301`, `302`, `307`, or `308`).
    #[must_use]
    pub const fn as_u16(self) -> u16 {
        self as u16
    }

    /// Parses a numeric HTTP redirect status code into [`RedirectType`].
    ///
    /// # Errors
    ///
    /// Returns [`LinkError::InvalidEnum`] if `code` is not `301`, `302`, `307`, or `308`.
    pub fn from_u16(code: u16) -> Result<Self, LinkError> {
        match code {
            301 => Ok(Self::Permanent301),
            302 => Ok(Self::Found302),
            307 => Ok(Self::Temporary307),
            308 => Ok(Self::Permanent308),
            _ => Err(LinkError::InvalidEnum {
                kind: "RedirectType",
                value: code.to_string(),
            }),
        }
    }
}

impl fmt::Display for RedirectType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_u16())
    }
}

impl FromStr for RedirectType {
    type Err = LinkError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let trimmed = value.trim();
        let code: u16 = trimmed.parse().map_err(|_| LinkError::InvalidEnum {
            kind: "RedirectType",
            value: value.to_owned(),
        })?;
        Self::from_u16(code)
    }
}

impl Serialize for RedirectType {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u16(self.as_u16())
    }
}

impl<'de> Deserialize<'de> for RedirectType {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let code = u16::deserialize(deserializer)?;
        Self::from_u16(code).map_err(serde::de::Error::custom)
    }
}

/// Visitor device classification produced by User-Agent detection.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DeviceType {
    /// Desktop / laptop browser.
    Desktop,
    /// Smartphone or mobile handset.
    Mobile,
    /// Tablet device (e.g. iPad, Android tablet, Windows Touch).
    Tablet,
    /// Automated crawler, social preview fetcher, or CLI HTTP client.
    Bot,
    /// Empty or unclassified User-Agent (default).
    #[default]
    Other,
}

impl DeviceType {
    /// Returns the lowercase wire/database string value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Desktop => "desktop",
            Self::Mobile => "mobile",
            Self::Tablet => "tablet",
            Self::Bot => "bot",
            Self::Other => "other",
        }
    }
}

impl fmt::Display for DeviceType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for DeviceType {
    type Err = LinkError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "desktop" => Ok(Self::Desktop),
            "mobile" => Ok(Self::Mobile),
            "tablet" => Ok(Self::Tablet),
            "bot" => Ok(Self::Bot),
            "other" => Ok(Self::Other),
            _ => Err(LinkError::InvalidEnum {
                kind: "DeviceType",
                value: value.to_owned(),
            }),
        }
    }
}

/// Supported retargeting pixel providers for HTML Pixel Bridge interstitials.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PixelProvider {
    /// Meta / Facebook Pixel (`fbq`).
    Meta,
    /// TikTok Pixel (`ttq`).
    TikTok,
    /// Google Analytics 4 (`gtag`).
    Ga4,
    /// Snapchat Pixel (`snaptr`).
    Snapchat,
    /// Custom inline HTML/script (requires `allow_custom_scripts = true`).
    Custom,
}

impl PixelProvider {
    /// Returns the lowercase wire/database string value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Meta => "meta",
            Self::TikTok => "tiktok",
            Self::Ga4 => "ga4",
            Self::Snapchat => "snapchat",
            Self::Custom => "custom",
        }
    }
}

impl fmt::Display for PixelProvider {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for PixelProvider {
    type Err = LinkError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value.trim().to_ascii_lowercase().as_str() {
            "meta" => Ok(Self::Meta),
            "tiktok" => Ok(Self::TikTok),
            "ga4" => Ok(Self::Ga4),
            "snapchat" => Ok(Self::Snapchat),
            "custom" => Ok(Self::Custom),
            _ => Err(LinkError::InvalidEnum {
                kind: "PixelProvider",
                value: value.to_owned(),
            }),
        }
    }
}
