# linkxtr-links

[![Crates.io Version](https://img.shields.io/crates/v/linkxtr-links)](https://crates.io/crates/linkxtr-links)
[![Crates.io Total Downloads](https://img.shields.io/crates/d/linkxtr-links)](https://crates.io/crates/linkxtr-links)
[![docs.rs](https://docs.rs/linkxtr-links/badge.svg)](https://docs.rs/linkxtr-links)
[![Crates.io License](https://img.shields.io/crates/l/linkxtr-links)](LICENSE)
[![CI](https://github.com/Linkxtr/linkxtr-links/actions/workflows/ci.yml/badge.svg?branch=1.x)](https://github.com/Linkxtr/linkxtr-links/actions/workflows/ci.yml)

Headless short links, retargeting pixels, privacy-first click tracking, and portable funnel analytics for **Rust** and **Laravel for Rust** (`laravel-rust`), engineered with full [`SPEC.md`](https://github.com/Linkxtr/laravel-links/blob/1.x/SPEC.md) behavioral parity to [`linkxtr/laravel-links`](https://github.com/Linkxtr/laravel-links).

- Repository: [`https://github.com/Linkxtr/linkxtr-links`](https://github.com/Linkxtr/linkxtr-links)
- Documentation: [`https://docs.rs/linkxtr-links`](https://docs.rs/linkxtr-links)

## Key Features

- `#![forbid(unsafe_code)]` with typed `LinkError` mapping cleanly to HTTP status codes (`404`, `410`, `403`, `422`, `500`)
- **Cache-first redirect resolution** (`InMemoryLinkCache` TTL cache + pluggable `LinkCache` trait) with automatic invalidation on updates, soft-deletes, and `max_clicks` exhaustion
- **Full validation lifecycle**: `LinkStatus` (`active`, `paused`, `archived`), `expires_at` checks, `max_clicks` caps, and bcrypt password protection (`403` HTML challenge -> `POST /{prefix}/{slug}/verify` -> `302` unlock)
- **Lossless UTM & `#fragment` merging** (`merge_utm_params`): preserves non-colliding query parameters, overwrites colliding UTM keys, ignores empty/`None` values, and keeps `#fragments` and ports intact
- **XSS-hardened HTML Pixel Bridge** (`PixelScriptRenderer`): Meta (`fbq`), TikTok (`ttq`), GA4 (`gtag`), Snapchat (`snaptr`), and opt-in `Custom` (`allow_custom_scripts`) with hex-escaped JSON (`\u003C`, `\u003E`, `\u0026`, `\u0027`, `\u0022`), HTML escaping, `delay_ms` JS redirect, and `<meta http-equiv="refresh">` fallback
- **Privacy-first click attribution**: monthly rotating HMAC-SHA256 `ip_hash` (never persists raw client IPs), lowercased `Referer` domain extraction, and QR scan detection (`?src=qr`)
- **Edge & local GeoIP + UA detection**: `CloudflareGeoDetector` (`CF-IPCountry`, `CloudFront-Viewer-*`, `X-Country-Code`), `MaxMindGeoDetector` (with `MaxMindReader` hook & graceful fallback), `NullGeoDetector`, and `LightweightAgentDetector`
- **All 5 Laravel SQL dialects + Real SQLite store**: `SqlSchema` & `SqlQueryBuilder` for `Sqlite`, `Mysql` (`utf8mb4_bin` case-sensitive slugs), `MariaDb`, `Postgres`, and `SqlServer` (`ON DELETE NO ACTION` safe FKs), plus bundled `SqliteLinkStore` and thread-safe `InMemoryStore`
- **Portable Funnel Analytics** (`LinkAnalytics`): `clicks_per_day`, `country_by_link_matrix`, and `campaign_funnel_comparison`
- **First-class HTTP & Laravel for Rust integration**: `LinksServiceProvider`, `LARAVEL_LINKS_*` env config, `laravel::session` password gate, and standalone `links_router` for `axum`

---

## Installation

### With Laravel for Rust, SQLite & Axum (default)

```bash
cargo add linkxtr-links
```

### Pure-Rust Headless Core (no `laravel-rust`, `rusqlite`, or `axum`)

```bash
cargo add linkxtr-links --no-default-features
```

### Feature Flags

| Feature | Default | Description |
| :--- | :---: | :--- |
| `laravel` | Yes | Enables `LinksServiceProvider`, `LARAVEL_LINKS_*` env loading, `laravel::session` routes, and `axum` |
| `sqlite` | Yes | Enables `SqliteLinkStore` backed by bundled `rusqlite` |
| `axum` | Yes | Enables standalone `links_router` and `axum::response::IntoResponse` for `ResolutionOutcome` |

---

## Quickstart (Headless / SQLite)

```rust
use std::collections::BTreeMap;
use std::sync::Arc;
use linkxtr_links::prelude::*;

# fn main() -> Result<(), LinkError> {
let store = Arc::new(SqliteLinkStore::in_memory()?);
let manager = LinkManager::from_config(LinksConfig::default(), store);

// Create a campaign & retargeting pixel
let campaign = manager.create_campaign(NewLinkCampaign::new("Spring Launch", "spring-2026"))?;
let pixel = manager.create_pixel(NewLinkPixel::new("Primary Meta", PixelProvider::Meta, "1234567890"))?;

// Create a short link with UTM overrides & pixel bridge
let mut input = NewLink::new("spring-offer", "https://example.com/pricing?plan=pro#annual");
input.campaign_id = Some(campaign.id);
input.redirect_type = RedirectType::Permanent301;
input.utm_params = Some(BTreeMap::from([
    ("utm_source".to_owned(), Some("newsletter".to_owned())),
    ("utm_medium".to_owned(), Some("email".to_owned())),
]));

let link = manager.create_link(input, &[pixel.id])?;

// Resolve a click (returns 200 Pixel Bridge HTML + PendingClick for async ingestion)
let (outcome, pending) = manager.resolve(
    &link.slug,
    None,
    &ClickContext {
        ip_address: Some("203.0.113.10".to_owned()),
        query_string: Some("src=qr".to_owned()),
        ..Default::default()
    },
)?;

if let Some(click) = pending {
    manager.redirection().ingest_click(&click)?;
}

let daily = manager.analytics().clicks_per_day(Some(link.id), None, None, None)?;
assert_eq!(daily[0].qr_scans, 1);
# Ok(())
# }
```

---

## Laravel for Rust Integration

Register `LinksServiceProvider` on `Application::configure()` to load `LARAVEL_LINKS_*` settings, bind `LinkStore` / `LinkManager` / `ClickWorker`, and mount `GET /{prefix}/{slug}` & `POST /{prefix}/{slug}/verify`:

```rust
use std::process::ExitCode;
use laravel::Application;
use linkxtr_links::laravel::LinksServiceProvider;

fn main() -> ExitCode {
    Application::configure()
        .with_providers(|providers| {
            providers.add(LinksServiceProvider);
        })
        .run()
}
```

### Environment Variables

| Variable | Default | Description |
| :--- | :--- | :--- |
| `LARAVEL_LINKS_ROUTES_ENABLED` | `true` | Auto-register `GET /{prefix}/{slug}` and `POST /{prefix}/{slug}/verify` |
| `LARAVEL_LINKS_PREFIX` | `l` | URL prefix for short-link routes |
| `LARAVEL_LINKS_DOMAIN` | `None` | Optional dedicated short-link domain |
| `LARAVEL_LINKS_DEFAULT_REDIRECT_TYPE` | `302` | Fallback status code (`301`, `302`, `307`, `308`) |
| `LARAVEL_LINKS_TENANCY_COLUMN` | `tenant_id` | Tenant identifier column name |
| `LARAVEL_LINKS_OWNER_ENABLED` | `false` | Enable polymorphic owner tracking |
| `LARAVEL_LINKS_GEO_DRIVER` | `cloudflare` | GeoIP driver (`cloudflare`, `maxmind`, `null`) |
| `LARAVEL_LINKS_MAXMIND_DATABASE_PATH` | `None` | Path to MaxMind `.mmdb` City database |
| `LARAVEL_LINKS_PIXEL_DELAY_MS` | `250` | Interstitial JS redirect delay in ms |
| `LARAVEL_LINKS_ALLOW_CUSTOM_SCRIPTS` | `false` | Allow rendering `PixelProvider::Custom` scripts |
| `LARAVEL_LINKS_CACHE_ENABLED` | `true` | Enable cache-first slug resolution |
| `LARAVEL_LINKS_CACHE_PREFIX` | `laravel-links:slug:` | Cache key prefix |
| `LARAVEL_LINKS_CACHE_TTL` | `86400` | Cache TTL in seconds |
| `LARAVEL_LINKS_IP_HASH_SALT` | `APP_KEY` / fallback | Base HMAC-SHA256 salt for monthly rotating IP hashes |
| `LARAVEL_LINKS_QR_QUERY_PARAM` | `src` | Query parameter name for QR attribution |
| `LARAVEL_LINKS_QR_QUERY_VALUE` | `qr` | Query parameter value marking `is_qr_scan = true` |

---

## Multi-Dialect SQL Schema & Query Builder

Generate `SPEC.md`-compliant 5-table migrations (`link_campaigns`, `links`, `link_pixels`, `link_pixel`, `link_clicks`) and parameterized analytics queries for **SQLite, MySQL, MariaDB, PostgreSQL, and SQL Server**:

```rust
use linkxtr_links::config::TableNames;
use linkxtr_links::store::{SqlDialect, SqlQueryBuilder, SqlSchema};

let schema = SqlSchema::new(SqlDialect::Postgres, TableNames::default(), "tenant_id");
let migration_sql = schema.up_sql();

let qb = SqlQueryBuilder::new(SqlDialect::Postgres, TableNames::default(), "tenant_id");
let stmt = qb.find_link_by_slug("spring-offer", Some("acme"));
assert!(stmt.sql.contains("$1"));
```

---

## License

MIT License — see [LICENSE](LICENSE).
