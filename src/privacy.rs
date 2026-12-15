//! Privacy-preserving monthly rotating HMAC-SHA256 IP hashing, referrer extraction, and QR
//! attribution helpers matching `SPEC.md` Section 6.

use chrono::{DateTime, Utc};
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use url::{Url, form_urlencoded};

type HmacSha256 = Hmac<Sha256>;

/// Default fallback salt when neither `privacy.ip_hash_salt` nor `APP_KEY` is configured.
pub const DEFAULT_IP_HASH_SALT: &str = "laravel-links-default-salt";

/// Computes a 64-character lowercase hex monthly rotating HMAC-SHA256 digest of `client_ip`.
///
/// Key derivation per `SPEC.md`:
/// - `base_salt = custom_salt` if non-empty, else `DEFAULT_IP_HASH_SALT`
/// - `monthly_salt = "{base_salt}-{YYYY-MM}"` (UTC)
/// - `ip_hash = HMAC-SHA256(key = monthly_salt, message = client_ip)`
#[must_use]
pub fn hash_ip(client_ip: &str, base_salt: Option<&str>, now: DateTime<Utc>) -> String {
    let resolved_base = base_salt
        .filter(|salt| !salt.is_empty())
        .unwrap_or(DEFAULT_IP_HASH_SALT);
    let monthly_salt = format!("{resolved_base}-{}", now.format("%Y-%m"));

    let mut mac =
        HmacSha256::new_from_slice(monthly_salt.as_bytes()).expect("HMAC accepts any key length");
    mac.update(client_ip.as_bytes());
    hex::encode(mac.finalize().into_bytes())
}

/// Extracts and lowercases the hostname from an HTTP `Referer` header URL.
#[must_use]
pub fn extract_referrer_domain(referrer: Option<&str>) -> Option<String> {
    let raw = referrer?.trim();
    if raw.is_empty() {
        return None;
    }

    let parsed = Url::parse(raw).ok()?;
    parsed.host_str().map(str::to_ascii_lowercase)
}

/// Returns `true` when the raw URL query string contains `param=expected` (default `?src=qr`).
#[must_use]
pub fn is_qr_scan_query(query: Option<&str>, param: &str, expected: &str) -> bool {
    let Some(raw_query) = query else {
        return false;
    };

    form_urlencoded::parse(raw_query.as_bytes())
        .any(|(key, value)| key == param && value == expected)
}
