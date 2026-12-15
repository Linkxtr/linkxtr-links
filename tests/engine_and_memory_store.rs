use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::{Duration as ChronoDuration, TimeZone, Utc};
use http::{HeaderMap, HeaderValue};
use linkxtr_links::cache::{InMemoryLinkCache, LinkCache, build_cache_key};
use linkxtr_links::config::LinksConfig;
use linkxtr_links::detectors::{CloudflareGeoDetector, LightweightAgentDetector};
use linkxtr_links::engine::{ClickContext, ClickWorker, ResolutionOutcome};
use linkxtr_links::enums::{LinkStatus, PixelProvider, RedirectType};
use linkxtr_links::error::LinkError;
use linkxtr_links::manager::LinkManager;
use linkxtr_links::models::{LinkUpdate, NewLink, NewLinkCampaign, NewLinkPixel};
use linkxtr_links::store::{InMemoryStore, LinkStore};

fn make_manager(cfg: LinksConfig) -> (Arc<InMemoryStore>, Arc<InMemoryLinkCache>, LinkManager) {
    let store = Arc::new(InMemoryStore::new());
    let cache = Arc::new(InMemoryLinkCache::new());
    let mgr = LinkManager::with_drivers(
        cfg,
        Arc::clone(&store) as Arc<dyn LinkStore>,
        Arc::clone(&cache) as Arc<dyn LinkCache>,
        Arc::new(CloudflareGeoDetector),
        Arc::new(LightweightAgentDetector),
    );
    (store, cache, mgr)
}

#[test]
fn redirect_lifecycle_cache_expiry_max_clicks_and_password_gate() {
    let cfg = LinksConfig::default();
    let (_store, cache, mgr) = make_manager(cfg.clone());

    let mut link_input = NewLink::new("vip-launch", "https://example.com/deck?plan=pro#top");
    link_input.redirect_type = RedirectType::Permanent301;
    link_input.max_clicks = Some(2);
    link_input.password = Some("secret-2026".to_owned());
    link_input.utm_params = Some(BTreeMap::from([(
        "utm_source".to_owned(),
        Some("vip".to_owned()),
    )]));

    let link = mgr.create_link(link_input, &[]).unwrap();
    assert_eq!(mgr.short_url(&link.slug), "/l/vip-launch");
    assert!(link.password_hash.is_some());

    // 1. Unauthenticated request renders 403 password challenge & populates cache
    let (outcome, pending) = mgr
        .resolve("vip-launch", None, &ClickContext::default())
        .unwrap();
    assert!(pending.is_none());
    match outcome {
        ResolutionOutcome::PasswordChallenge { status, slug, html } => {
            assert_eq!(status, 403);
            assert_eq!(slug, "vip-launch");
            assert!(html.contains("/l/vip-launch/verify"));
        }
        other => panic!("expected PasswordChallenge, got {other:?}"),
    }

    let cache_key = build_cache_key(&cfg.cache.prefix, "vip-launch", None);
    assert!(cache.get(&cache_key).unwrap().is_some());

    // 2. Wrong password returns InvalidPassword
    let wrong = mgr
        .redirection()
        .verify_password_for_slug("vip-launch", None, "wrong");
    assert_eq!(wrong.unwrap_err(), LinkError::InvalidPassword);

    // 3. Valid password unlocks session
    let verified = mgr
        .redirection()
        .verify_password_for_slug("vip-launch", None, "secret-2026")
        .unwrap();
    assert_eq!(verified.id, link.id);

    // 4. Click #1 & #2 succeed; max_clicks invalidates cache on ingest so Click #3 hits LimitReached
    let mut headers = HeaderMap::new();
    headers.insert("CF-IPCountry", HeaderValue::from_static("us"));
    let authed_ctx = ClickContext {
        ip_address: Some("198.51.100.77".to_owned()),
        headers,
        user_agent: Some("Mozilla/5.0 (iPhone; CPU iPhone OS 17_0) Mobile Safari/604.1".into()),
        referrer: Some("https://News.YCombinator.com/item?id=1".to_owned()),
        query_string: Some("src=qr".to_owned()),
        is_session_authenticated: true,
        csrf_token: None,
        timestamp: None,
    };

    for _ in 0..2 {
        let (out, click) = mgr.resolve("vip-launch", None, &authed_ctx).unwrap();
        match out {
            ResolutionOutcome::Redirect { status, location } => {
                assert_eq!(status, RedirectType::Permanent301);
                assert_eq!(
                    location,
                    "https://example.com/deck?plan=pro&utm_source=vip#top"
                );
            }
            other => panic!("expected Redirect, got {other:?}"),
        }
        let persisted = mgr.redirection().ingest_click(&click.unwrap()).unwrap();
        assert_eq!(persisted.ip_hash.len(), 64);
        assert_ne!(persisted.ip_hash, "198.51.100.77");
        assert!(persisted.is_qr_scan);
        assert_eq!(persisted.country_code.as_deref(), Some("US"));
        assert_eq!(
            persisted.referrer_domain.as_deref(),
            Some("news.ycombinator.com")
        );
    }

    // Cache was evicted on max_clicks click; next request reads clicks_count == 2 -> 410 LimitReached
    assert!(cache.get(&cache_key).unwrap().is_none());
    let exhausted = mgr.resolve("vip-launch", None, &authed_ctx);
    assert_eq!(exhausted.unwrap_err(), LinkError::LimitReached);

    // 5. Updating status to Paused and clearing max_clicks invalidates cache & returns 410 Expired
    let upd = LinkUpdate {
        max_clicks: Some(None),
        status: Some(LinkStatus::Paused),
        ..Default::default()
    };
    mgr.update_link(link.id, upd, None).unwrap();
    assert_eq!(
        mgr.resolve("vip-launch", None, &authed_ctx).unwrap_err(),
        LinkError::Expired
    );

    // 6. Soft-delete returns 404 NotFound
    assert!(mgr.delete_link(link.id).unwrap());
    assert!(matches!(
        mgr.resolve("vip-launch", None, &authed_ctx).unwrap_err(),
        LinkError::NotFound(_)
    ));
}

#[test]
fn pixel_bridge_custom_script_gate_and_async_click_worker_analytics() {
    let cfg = LinksConfig {
        domain: Some("go.linkx.tr".to_owned()),
        ..Default::default()
    };
    let (store, _cache, mgr) = make_manager(cfg);

    let camp1 = mgr
        .create_campaign(NewLinkCampaign::new("Spring Launch", "spring-2026"))
        .unwrap();
    let camp2 = mgr
        .create_campaign(NewLinkCampaign::new("Winter Promo", "winter-2026"))
        .unwrap();

    let meta = mgr
        .create_pixel(NewLinkPixel::new("Meta", PixelProvider::Meta, "111222333"))
        .unwrap();
    let mut custom_input = NewLinkPixel::new("Custom", PixelProvider::Custom, "custom-1");
    custom_input.custom_script = Some("<script>window.customTracked = true;</script>".to_owned());
    let custom = mgr.create_pixel(custom_input).unwrap();

    let mut l1 = NewLink::new("spring-offer", "https://example.com/offer");
    l1.campaign_id = Some(camp1.id);
    let link1 = mgr.create_link(l1, &[meta.id, custom.id]).unwrap();
    assert_eq!(
        mgr.short_url("spring-offer"),
        "https://go.linkx.tr/l/spring-offer"
    );

    let mut l2 = NewLink::new("winter-offer", "https://example.com/winter");
    l2.campaign_id = Some(camp2.id);
    let link2 = mgr.create_link(l2, &[]).unwrap();

    // Custom script is excluded because allow_custom_scripts = false, Meta pixel renders HTTP 200 bridge
    let worker = ClickWorker::spawn(Arc::clone(mgr.redirection()));
    let day1 = Utc.with_ymd_and_hms(2026, 12, 10, 12, 0, 0).unwrap();
    let day2 = day1 + ChronoDuration::days(1);

    let mut cf_us = HeaderMap::new();
    cf_us.insert("CF-IPCountry", HeaderValue::from_static("US"));

    let (outcome, pending1) = mgr
        .resolve(
            "spring-offer",
            None,
            &ClickContext {
                ip_address: Some("10.0.0.1".to_owned()),
                headers: cf_us.clone(),
                user_agent: Some("Mozilla/5.0 (Macintosh; Intel Mac OS X) Chrome/120".to_owned()),
                query_string: Some("src=qr".to_owned()),
                timestamp: Some(day1),
                ..Default::default()
            },
        )
        .unwrap();

    match outcome {
        ResolutionOutcome::PixelBridge {
            status,
            html,
            destination_url,
        } => {
            assert_eq!(status, 200);
            assert_eq!(destination_url, "https://example.com/offer");
            assert!(html.contains("fbq('init', \"111222333\")"));
            assert!(!html.contains("window.customTracked"));
        }
        other => panic!("expected PixelBridge, got {other:?}"),
    }
    worker.dispatch(pending1.unwrap()).unwrap();

    // Repeat same IP on day1 (not unique) + bot on day2 + unknown geo on link2
    let (_, p2) = mgr
        .resolve(
            "spring-offer",
            None,
            &ClickContext {
                ip_address: Some("10.0.0.1".to_owned()),
                headers: cf_us,
                user_agent: Some("Googlebot/2.1".to_owned()),
                timestamp: Some(day2),
                ..Default::default()
            },
        )
        .unwrap();
    worker.dispatch(p2.unwrap()).unwrap();

    let (_, p3) = mgr
        .resolve(
            "winter-offer",
            None,
            &ClickContext {
                ip_address: Some("10.0.0.2".to_owned()),
                headers: HeaderMap::new(),
                user_agent: Some("Mozilla/5.0 (Windows NT 10.0) Firefox/121.0".to_owned()),
                timestamp: Some(day2),
                ..Default::default()
            },
        )
        .unwrap();
    worker.dispatch(p3.unwrap()).unwrap();

    worker.shutdown();

    let updated_l1 = store.find_link_by_id(link1.id).unwrap().unwrap();
    assert_eq!(updated_l1.clicks_count, 2);

    let daily = mgr
        .analytics()
        .clicks_per_day(Some(link1.id), None, None, None)
        .unwrap();
    assert_eq!(daily.len(), 2);
    assert_eq!(daily[0].date, "2026-12-10");
    assert_eq!(daily[0].total_clicks, 1);
    assert_eq!(daily[0].unique_visitors, 1);
    assert_eq!(daily[0].qr_scans, 1);
    assert_eq!(daily[1].date, "2026-12-11");
    assert_eq!(daily[1].total_clicks, 1);
    assert_eq!(daily[1].qr_scans, 0);

    let matrix = mgr
        .analytics()
        .country_by_link_matrix(None, None, None, None)
        .unwrap();
    assert_eq!(matrix.len(), 2);
    assert_eq!(matrix[0].country_code, "US");
    assert_eq!(matrix[0].link_id, link1.id);
    assert_eq!(matrix[0].total_clicks, 2);
    assert_eq!(matrix[0].unique_visitors, 1);
    assert_eq!(matrix[1].country_code, "UNKNOWN");
    assert_eq!(matrix[1].link_id, link2.id);

    let funnel = mgr
        .analytics()
        .campaign_funnel_comparison(None, None, None)
        .unwrap();
    assert_eq!(funnel.len(), 2);
    assert_eq!(funnel[0].campaign_slug, "spring-2026");
    assert_eq!(funnel[0].total_links, 1);
    assert_eq!(funnel[0].total_clicks, 2);
    assert_eq!(funnel[0].unique_visitors, 1);
    assert_eq!(funnel[0].qr_scans, 1);
    assert_eq!(funnel[0].human_clicks, 1);
    assert_eq!(funnel[0].bot_clicks, 1);
}

#[test]
fn tenant_isolation_separates_links_cache_and_analytics() {
    let (_store, _cache, mgr) = make_manager(LinksConfig::default());

    let mut t1_link = NewLink::new("pricing-a", "https://acme.example.com");
    t1_link.tenant_id = Some("acme".to_owned());
    mgr.create_link(t1_link, &[]).unwrap();

    let mut t2_link = NewLink::new("pricing-b", "https://beta.example.com");
    t2_link.tenant_id = Some("beta".to_owned());
    mgr.create_link(t2_link, &[]).unwrap();

    assert!(
        mgr.find_by_slug("pricing-a", Some("acme"))
            .unwrap()
            .is_some()
    );
    assert!(
        mgr.find_by_slug("pricing-a", Some("beta"))
            .unwrap()
            .is_none()
    );

    let (_, p) = mgr
        .resolve(
            "pricing-a",
            Some("acme"),
            &ClickContext {
                ip_address: Some("1.1.1.1".to_owned()),
                ..Default::default()
            },
        )
        .unwrap();
    mgr.redirection().ingest_click(&p.unwrap()).unwrap();

    let acme_daily = mgr
        .analytics()
        .clicks_per_day(None, None, None, Some("acme"))
        .unwrap();
    let beta_daily = mgr
        .analytics()
        .clicks_per_day(None, None, None, Some("beta"))
        .unwrap();
    assert_eq!(acme_daily.len(), 1);
    assert!(beta_daily.is_empty());
}
