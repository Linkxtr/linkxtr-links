# Changelog

All notable changes to `linkxtr-links` will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.1.0] - 2026-12-15

### Added
- Full `SPEC.md` domain enums (`LinkStatus`, `RedirectType`, `DeviceType`, `PixelProvider`), typed `LinkError`, and cross-runtime DTOs (`CachedLink`, `GeoLocation`, `ClientDeviceProfile`, `PixelPayload`, `DailyClicksPoint`, `CountryLinkMatrixRow`, `CampaignFunnelSummary`).
- `InMemoryStore`, multi-dialect `SqlSchema` & `SqlQueryBuilder` (`Sqlite`, `Mysql`, `MariaDb`, `Postgres`, `SqlServer`), and bundled `SqliteLinkStore`.
- `CloudflareGeoDetector`, `MaxMindGeoDetector` (with `MaxMindReader` hook), `NullGeoDetector`, and `LightweightAgentDetector`.
- XSS-hardened `PixelScriptRenderer`, `render_pixel_bridge_html`, and `render_password_challenge_html`.
- Lossless `merge_utm_params`, monthly rotating HMAC-SHA256 `hash_ip`, referrer domain extraction, and `?src=qr` attribution.
- `LinkRedirectionEngine`, `ClickWorker`, `LinkAnalytics`, `LinkManager`, Axum `links_router`, and `LinksServiceProvider` for `laravel-rust`.
