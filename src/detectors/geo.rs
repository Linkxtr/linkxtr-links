//! GeoIP detection contracts and drivers (`cloudflare`, `maxmind`, `null`).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use http::HeaderMap;

use crate::models::GeoLocation;

/// Contract for resolving visitor country and city from request headers and/or IP address.
pub trait GeoDetector: Send + Sync {
    /// Detects visitor country code and city from headers and optional transient IP address.
    fn detect(&self, headers: &HeaderMap, ip_address: Option<&str>) -> GeoLocation;
}

/// Edge/CDN GeoIP detector (`Cloudflare`, `CloudFront`, and generic `X-Country-Code` / `X-City`).
///
/// Header precedence (case-insensitive):
/// - Country: `CF-IPCountry` -> `CloudFront-Viewer-Country` -> `X-Country-Code` (`^[A-Za-z]{2}$`)
/// - City: `CF-IPCity` -> `CloudFront-Viewer-City` -> `X-City` (trimmed, capped at 100 chars)
#[derive(Debug, Default, Clone, Copy)]
pub struct CloudflareGeoDetector;

impl GeoDetector for CloudflareGeoDetector {
    fn detect(&self, headers: &HeaderMap, _ip_address: Option<&str>) -> GeoLocation {
        let country = first_header(
            headers,
            &[
                "cf-ipcountry",
                "cloudfront-viewer-country",
                "x-country-code",
            ],
        )
        .and_then(normalize_country_code);

        let city = first_header(headers, &["cf-ipcity", "cloudfront-viewer-city", "x-city"])
            .and_then(normalize_city);

        GeoLocation {
            country_code: country,
            city,
        }
    }
}

/// Pluggable reader hook for local MaxMind `.mmdb` City database lookups.
pub trait MaxMindReader: Send + Sync {
    /// Looks up city/country metadata for `ip_address` in the database at `database_path`.
    fn lookup_city(&self, database_path: &Path, ip_address: &str) -> Option<GeoLocation>;
}

/// Local MaxMind `.mmdb` GeoIP detector with graceful `(None, None)` fallback.
///
/// Returns `(None, None)` when IP address is absent, `database_path` is unset or missing on disk,
/// no [`MaxMindReader`] backend is configured, or lookup returns nothing.
#[derive(Clone)]
pub struct MaxMindGeoDetector {
    database_path: Option<PathBuf>,
    reader: Option<Arc<dyn MaxMindReader>>,
}

impl std::fmt::Debug for MaxMindGeoDetector {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MaxMindGeoDetector")
            .field("database_path", &self.database_path)
            .field("has_reader", &self.reader.is_some())
            .finish()
    }
}

impl MaxMindGeoDetector {
    /// Creates a new [`MaxMindGeoDetector`] with an optional `.mmdb` path and optional reader hook.
    #[must_use]
    pub fn new(database_path: Option<PathBuf>, reader: Option<Arc<dyn MaxMindReader>>) -> Self {
        Self {
            database_path,
            reader,
        }
    }
}

impl GeoDetector for MaxMindGeoDetector {
    fn detect(&self, _headers: &HeaderMap, ip_address: Option<&str>) -> GeoLocation {
        let Some(ip) = ip_address.map(str::trim).filter(|ip| !ip.is_empty()) else {
            return GeoLocation::empty();
        };
        let Some(path) = self.database_path.as_deref().filter(|path| path.is_file()) else {
            return GeoLocation::empty();
        };
        let Some(reader) = self.reader.as_ref() else {
            return GeoLocation::empty();
        };
        let Some(raw) = reader.lookup_city(path, ip) else {
            return GeoLocation::empty();
        };

        GeoLocation {
            country_code: raw.country_code.as_deref().and_then(normalize_country_code),
            city: raw.city.as_deref().and_then(normalize_city),
        }
    }
}

/// No-op GeoIP detector that always returns `(None, None)`.
#[derive(Debug, Default, Clone, Copy)]
pub struct NullGeoDetector;

impl GeoDetector for NullGeoDetector {
    fn detect(&self, _headers: &HeaderMap, _ip_address: Option<&str>) -> GeoLocation {
        GeoLocation::empty()
    }
}

fn first_header<'a>(headers: &'a HeaderMap, names: &[&str]) -> Option<&'a str> {
    names
        .iter()
        .find_map(|name| headers.get(*name).and_then(|val| val.to_str().ok()))
}

fn normalize_country_code(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.len() == 2 && trimmed.bytes().all(|b| b.is_ascii_alphabetic()) {
        Some(trimmed.to_ascii_uppercase())
    } else {
        None
    }
}

fn normalize_city(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.chars().take(100).collect())
}
