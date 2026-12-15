use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use chrono::{TimeZone, Utc};
use http::{HeaderMap, HeaderValue};
use linkxtr_links::detectors::{
    CloudflareGeoDetector, DeviceDetector, GeoDetector, LightweightAgentDetector,
    MaxMindGeoDetector, MaxMindReader, NullGeoDetector,
};
use linkxtr_links::enums::{DeviceType, LinkStatus, PixelProvider, RedirectType};
use linkxtr_links::error::LinkError;
use linkxtr_links::models::{GeoLocation, PixelPayload};
use linkxtr_links::pixel::{
    PixelScriptRenderer, encode_js_hex, html_escape, render_password_challenge_html,
    render_pixel_bridge_html,
};
use linkxtr_links::privacy::{extract_referrer_domain, hash_ip, is_qr_scan_query};
use linkxtr_links::utm::merge_utm_params;

#[test]
fn enums_and_errors_match_spec_values() {
    assert_eq!(LinkStatus::Active.as_str(), "active");
    assert_eq!(LinkStatus::Paused.as_str(), "paused");
    assert_eq!(LinkStatus::Archived.as_str(), "archived");
    assert_eq!("PAUSED".parse::<LinkStatus>().unwrap(), LinkStatus::Paused);

    assert_eq!(RedirectType::Permanent301.as_u16(), 301);
    assert_eq!(RedirectType::Found302.as_u16(), 302);
    assert_eq!(RedirectType::Temporary307.as_u16(), 307);
    assert_eq!(RedirectType::Permanent308.as_u16(), 308);
    assert_eq!(
        serde_json::to_string(&RedirectType::Permanent308).unwrap(),
        "308"
    );
    assert_eq!(
        serde_json::from_str::<RedirectType>("307").unwrap(),
        RedirectType::Temporary307
    );
    assert!(RedirectType::from_u16(303).is_err());

    assert_eq!(DeviceType::Desktop.as_str(), "desktop");
    assert_eq!(DeviceType::Mobile.as_str(), "mobile");
    assert_eq!(DeviceType::Tablet.as_str(), "tablet");
    assert_eq!(DeviceType::Bot.as_str(), "bot");
    assert_eq!(DeviceType::Other.as_str(), "other");

    assert_eq!(PixelProvider::Meta.as_str(), "meta");
    assert_eq!(PixelProvider::TikTok.as_str(), "tiktok");
    assert_eq!(PixelProvider::Ga4.as_str(), "ga4");
    assert_eq!(PixelProvider::Snapchat.as_str(), "snapchat");
    assert_eq!(PixelProvider::Custom.as_str(), "custom");

    assert_eq!(LinkError::NotFound("x".into()).http_status(), 404);
    assert_eq!(LinkError::Expired.http_status(), 410);
    assert_eq!(LinkError::LimitReached.http_status(), 410);
    assert_eq!(LinkError::PasswordRequired.http_status(), 403);
    assert_eq!(LinkError::InvalidPassword.http_status(), 403);
}

#[test]
fn utm_merging_preserves_existing_params_overwrites_collisions_and_keeps_fragment() {
    let url = "https://example.com:8443/checkout?plan=pro&utm_source=old#summary";

    assert_eq!(merge_utm_params(url, None), url);

    let empty_only = BTreeMap::from([
        ("utm_source".to_owned(), None),
        ("utm_medium".to_owned(), Some(String::new())),
    ]);
    assert_eq!(merge_utm_params(url, Some(&empty_only)), url);

    let utms = BTreeMap::from([
        ("utm_source".to_owned(), Some("newsletter".to_owned())),
        ("utm_medium".to_owned(), Some("email".to_owned())),
        ("utm_campaign".to_owned(), Some("spring-launch".to_owned())),
        ("utm_content".to_owned(), None),
        ("utm_term".to_owned(), Some(String::new())),
    ]);

    let merged = merge_utm_params(url, Some(&utms));
    assert_eq!(
        merged,
        "https://example.com:8443/checkout?plan=pro&utm_source=newsletter&utm_campaign=spring-launch&utm_medium=email#summary"
    );

    let relative = "/pricing?tab=annual&utm_source=old#faq";
    assert_eq!(
        merge_utm_params(
            relative,
            Some(&BTreeMap::from([(
                "utm_source".to_owned(),
                Some("qr".to_owned())
            )]))
        ),
        "/pricing?tab=annual&utm_source=qr#faq"
    );
}

#[test]
fn monthly_rotating_hmac_ip_hash_and_attribution_helpers() {
    let dec = Utc.with_ymd_and_hms(2026, 12, 15, 10, 0, 0).unwrap();
    let jan = Utc.with_ymd_and_hms(2027, 1, 1, 0, 0, 0).unwrap();

    let h1 = hash_ip("203.0.113.42", Some("secret-salt"), dec);
    let h2 = hash_ip("203.0.113.42", Some("secret-salt"), dec);
    let h_next_month = hash_ip("203.0.113.42", Some("secret-salt"), jan);
    let h_default = hash_ip("203.0.113.42", None, dec);
    let h_empty_salt = hash_ip("203.0.113.42", Some(""), dec);

    assert_eq!(h1.len(), 64);
    assert!(
        h1.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    );
    assert_eq!(h1, h2);
    assert_ne!(h1, h_next_month);
    assert_eq!(h_default, h_empty_salt);
    assert_ne!(h1, h_default);

    assert_eq!(
        extract_referrer_domain(Some("https://Blog.Example.COM/posts/1?ref=top")),
        Some("blog.example.com".to_owned())
    );
    assert_eq!(extract_referrer_domain(Some("/relative")), None);
    assert_eq!(extract_referrer_domain(None), None);

    assert!(is_qr_scan_query(Some("foo=bar&src=qr"), "src", "qr"));
    assert!(!is_qr_scan_query(Some("src=email"), "src", "qr"));
    assert!(!is_qr_scan_query(None, "src", "qr"));
}

#[test]
fn pixel_renderer_and_bridge_are_xss_hardened_and_gate_custom_scripts() {
    let renderer = PixelScriptRenderer;
    let evil_id = "123</script><script>alert('xss')&\"";
    let custom = PixelPayload {
        provider: PixelProvider::Custom,
        pixel_id: "custom-1".to_owned(),
        custom_script: Some("  <script>console.log('ok');</script>  ".to_owned()),
    };

    let pixels = vec![
        PixelPayload {
            provider: PixelProvider::Meta,
            pixel_id: evil_id.to_owned(),
            custom_script: None,
        },
        PixelPayload {
            provider: PixelProvider::TikTok,
            pixel_id: "TT123".to_owned(),
            custom_script: None,
        },
        PixelPayload {
            provider: PixelProvider::Ga4,
            pixel_id: "G-TEST123".to_owned(),
            custom_script: None,
        },
        PixelPayload {
            provider: PixelProvider::Snapchat,
            pixel_id: "SNAP-1".to_owned(),
            custom_script: None,
        },
        custom.clone(),
    ];

    let without_custom = renderer.render_all(&pixels, false);
    assert!(without_custom.contains("fbq('init',"));
    assert!(without_custom.contains("ttq.load(\"TT123\")"));
    assert!(without_custom.contains("gtag('config', \"G-TEST123\")"));
    assert!(without_custom.contains("snaptr('init', \"SNAP-1\")"));
    assert!(!without_custom.contains("console.log('ok')"));
    assert!(!without_custom.contains("<script>alert('xss')"));
    assert!(without_custom.contains("\\u003C/script\\u003E"));

    let with_custom = renderer.render(&custom, true);
    assert_eq!(with_custom, "<script>console.log('ok');</script>");

    let evil_dest = "https://example.com/?q=</script><script>alert(1)</script>&a='\"";
    let bridge = render_pixel_bridge_html(evil_dest, &without_custom, 250);
    assert!(bridge.contains("content=\"1;url=https://example.com/?q=&lt;/script&gt;"));
    assert!(bridge.contains("window.location.replace(destination);"));
    assert!(bridge.contains("}, 250);"));
    assert!(!bridge.contains("var destination = \"https://example.com/?q=</script>"));

    let js_escaped = encode_js_hex("<>&'\"");
    assert_eq!(js_escaped, "\"\\u003C\\u003E\\u0026\\u0027\\u0022\"");
    assert_eq!(html_escape("<\"'&>"), "&lt;&quot;&#039;&amp;&gt;");

    let challenge = render_password_challenge_html(
        "vip<slug>",
        "/l/vip/verify",
        Some("Invalid <password>"),
        Some("csrf_123"),
    );
    assert!(challenge.contains("<code>vip&lt;slug&gt;</code>"));
    assert!(challenge.contains("<p role=\"alert\">Invalid &lt;password&gt;</p>"));
    assert!(challenge.contains("name=\"_token\" value=\"csrf_123\""));
}

#[test]
fn geo_detectors_follow_precedence_and_fallbacks() {
    let cf = CloudflareGeoDetector;
    let mut headers = HeaderMap::new();
    headers.insert("CloudFront-Viewer-Country", HeaderValue::from_static("de"));
    headers.insert("X-City", HeaderValue::from_static("  Berlin  "));
    let geo = cf.detect(&headers, None);
    assert_eq!(geo.country_code.as_deref(), Some("DE"));
    assert_eq!(geo.city.as_deref(), Some("Berlin"));

    headers.insert("CF-IPCountry", HeaderValue::from_static("eg"));
    let long_city = "A".repeat(150);
    headers.insert("CF-IPCity", HeaderValue::from_str(&long_city).unwrap());
    let geo = cf.detect(&headers, None);
    assert_eq!(geo.country_code.as_deref(), Some("EG"));
    assert_eq!(geo.city.as_deref().map(str::len), Some(100));

    headers.insert("CF-IPCountry", HeaderValue::from_static("INVALID"));
    let bad = cf.detect(&headers, None);
    assert_eq!(bad.country_code, None);

    assert_eq!(
        NullGeoDetector.detect(&headers, Some("1.2.3.4")),
        GeoLocation::empty()
    );

    struct StubReader;
    impl MaxMindReader for StubReader {
        fn lookup_city(&self, _path: &Path, ip: &str) -> Option<GeoLocation> {
            (ip == "8.8.8.8").then(|| GeoLocation {
                country_code: Some("us".to_owned()),
                city: Some("  Mountain View  ".to_owned()),
            })
        }
    }

    let missing_file = MaxMindGeoDetector::new(
        Some(Path::new("/nonexistent/GeoLite2-City.mmdb").to_path_buf()),
        Some(Arc::new(StubReader)),
    );
    assert_eq!(
        missing_file.detect(&headers, Some("8.8.8.8")),
        GeoLocation::empty()
    );

    let temp_db = std::env::temp_dir().join(format!("linkxtr_dummy_{}.mmdb", std::process::id()));
    std::fs::write(&temp_db, b"stub").unwrap();
    let maxmind = MaxMindGeoDetector::new(Some(temp_db.clone()), Some(Arc::new(StubReader)));
    let resolved = maxmind.detect(&headers, Some("8.8.8.8"));
    assert_eq!(resolved.country_code.as_deref(), Some("US"));
    assert_eq!(resolved.city.as_deref(), Some("Mountain View"));
    let _ = std::fs::remove_file(&temp_db);
}

#[test]
fn lightweight_agent_detector_matches_php_heuristics() {
    let d = LightweightAgentDetector;

    let empty = d.detect("");
    assert_eq!(empty.device_type, DeviceType::Other);
    assert!(!empty.is_robot);
    assert_eq!(empty.os, None);
    assert_eq!(empty.browser, None);

    for bot_ua in [
        "Googlebot/2.1 (+http://www.google.com/bot.html)",
        "curl/8.4.0",
        "facebookexternalhit/1.1",
        "Slackbot-LinkExpanding 1.0",
        "Python-urllib/3.12",
    ] {
        let res = d.detect(bot_ua);
        assert_eq!(res.device_type, DeviceType::Bot, "ua={bot_ua}");
        assert!(res.is_robot, "ua={bot_ua}");
        assert_eq!(res.os, None);
        assert_eq!(res.browser, None);
    }

    let ipad = d.detect("Mozilla/5.0 (iPad; CPU OS 17_0 like Mac OS X) AppleWebKit/605.1.15 Version/17.0 Safari/605.1.15");
    assert_eq!(ipad.device_type, DeviceType::Tablet);
    assert_eq!(ipad.os.as_deref(), Some("iOS"));
    assert_eq!(ipad.browser.as_deref(), Some("Safari"));

    let android_tablet = d.detect("Mozilla/5.0 (Linux; Android 13; SM-X700) AppleWebKit/537.36 Chrome/120.0.0.0 Safari/537.36");
    assert_eq!(android_tablet.device_type, DeviceType::Tablet);
    assert_eq!(android_tablet.os.as_deref(), Some("Android"));
    assert_eq!(android_tablet.browser.as_deref(), Some("Chrome"));

    let android_phone = d.detect("Mozilla/5.0 (Linux; Android 13; Pixel 7) AppleWebKit/537.36 Chrome/120.0.0.0 Mobile Safari/537.36");
    assert_eq!(android_phone.device_type, DeviceType::Mobile);
    assert_eq!(android_phone.os.as_deref(), Some("Android"));
    assert_eq!(android_phone.browser.as_deref(), Some("Chrome"));

    let win_edge = d.detect("Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/121.0.0.0 Safari/537.36 Edg/121.0.0.0");
    assert_eq!(win_edge.device_type, DeviceType::Desktop);
    assert_eq!(win_edge.os.as_deref(), Some("Windows 10/11"));
    assert_eq!(win_edge.browser.as_deref(), Some("Edge"));

    let mac_ff =
        d.detect("Mozilla/5.0 (Macintosh; Intel Mac OS X 14_2) Gecko/20100101 Firefox/122.0");
    assert_eq!(mac_ff.device_type, DeviceType::Desktop);
    assert_eq!(mac_ff.os.as_deref(), Some("macOS"));
    assert_eq!(mac_ff.browser.as_deref(), Some("Firefox"));
}
