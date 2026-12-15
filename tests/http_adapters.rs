#[cfg(feature = "axum")]
#[tokio::test]
async fn axum_router_handles_redirects_pixels_and_password_gate() {
    use std::sync::Arc;

    use axum::body::Body;
    use axum::http::{Request, StatusCode, header};
    use linkxtr_links::axum_adapter::{LinksRouterState, links_router};
    use linkxtr_links::config::LinksConfig;
    use linkxtr_links::enums::{PixelProvider, RedirectType};
    use linkxtr_links::manager::LinkManager;
    use linkxtr_links::models::{NewLink, NewLinkPixel};
    use linkxtr_links::store::InMemoryStore;
    use tower::ServiceExt;

    let store = Arc::new(InMemoryStore::new());
    let manager = Arc::new(LinkManager::from_config(LinksConfig::default(), store));

    let mut plain = NewLink::new("docs", "https://docs.linkx.tr/rust");
    plain.redirect_type = RedirectType::Permanent301;
    manager.create_link(plain, &[]).unwrap();

    let pixel = manager
        .create_pixel(NewLinkPixel::new("Meta", PixelProvider::Meta, "998877"))
        .unwrap();
    manager
        .create_link(NewLink::new("px", "https://example.com/offer"), &[pixel.id])
        .unwrap();

    let mut vip = NewLink::new("vip", "https://example.com/secret");
    vip.password = Some("open-sesame".to_owned());
    manager.create_link(vip, &[]).unwrap();

    let app = links_router(LinksRouterState::new(Arc::clone(&manager)));

    // 1. Direct 301 redirect
    let resp = app
        .clone()
        .oneshot(Request::get("/l/docs?src=qr").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::MOVED_PERMANENTLY);
    assert_eq!(
        resp.headers().get(header::LOCATION).unwrap(),
        "https://docs.linkx.tr/rust"
    );

    // 2. Missing -> 404
    let missing = app
        .clone()
        .oneshot(Request::get("/l/nope").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(missing.status(), StatusCode::NOT_FOUND);

    // 3. Pixel bridge -> 200 HTML
    let px_resp = app
        .clone()
        .oneshot(Request::get("/l/px").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(px_resp.status(), StatusCode::OK);

    // 4. Password gate -> 403 -> wrong password 403 -> right password 302 + cookie -> unlocked 302
    let locked = app
        .clone()
        .oneshot(Request::get("/l/vip").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(locked.status(), StatusCode::FORBIDDEN);

    let wrong = app
        .clone()
        .oneshot(
            Request::post("/l/vip/verify")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("password=wrong"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(wrong.status(), StatusCode::FORBIDDEN);

    let unlock = app
        .clone()
        .oneshot(
            Request::post("/l/vip/verify")
                .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
                .body(Body::from("password=open-sesame"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unlock.status(), StatusCode::FOUND);
    let set_cookie = unlock
        .headers()
        .get(header::SET_COOKIE)
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned();
    let cookie_pair = set_cookie.split(';').next().unwrap();

    let unlocked = app
        .oneshot(
            Request::get("/l/vip")
                .header(header::COOKIE, cookie_pair)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unlocked.status(), StatusCode::FOUND);
    assert_eq!(
        unlocked.headers().get(header::LOCATION).unwrap(),
        "https://example.com/secret"
    );
}

#[cfg(feature = "laravel")]
#[test]
fn laravel_service_provider_configures_routes_and_session_password_gate() {
    use laravel::Application;
    use laravel::config::Env;
    use laravel::http::StatusCode;
    use laravel::testing::MakesHttpRequests;
    use linkxtr_links::config::LinksConfig;
    use linkxtr_links::enums::RedirectType;
    use linkxtr_links::laravel::LinksServiceProvider;
    use linkxtr_links::manager::LinkManager;
    use linkxtr_links::models::NewLink;

    let app = Application::configure()
        .replace_env(Env::from_iter([
            (
                "APP_KEY",
                "base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=",
            ),
            ("LARAVEL_LINKS_PREFIX", "go"),
            ("LARAVEL_LINKS_PIXEL_DELAY_MS", "400"),
            ("LARAVEL_LINKS_ALLOW_CUSTOM_SCRIPTS", "true"),
        ]))
        .with_providers(|providers| {
            providers.add(LinksServiceProvider);
        })
        .create();

    let cfg = app.config().section::<LinksConfig>();
    assert_eq!(cfg.prefix, "go");
    assert_eq!(cfg.pixels.delay_ms, 400);
    assert!(cfg.pixels.allow_custom_scripts);
    assert_eq!(
        cfg.privacy.ip_hash_salt.as_deref(),
        Some("base64:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA=")
    );

    laravel::testing::__run(app.scope(|| async {
        let mgr = app.resolve::<LinkManager>().await;
        let mut l1 = NewLink::new("launch", "https://linkx.tr/docs");
        l1.redirect_type = RedirectType::Temporary307;
        mgr.create_link(l1, &[]).unwrap();

        let mut vip = NewLink::new("vip", "https://linkx.tr/vip-deck");
        vip.password = Some("rust-2026".to_owned());
        mgr.create_link(vip, &[]).unwrap();

        let resp = app.get("/go/launch").await;
        resp.assert_status(StatusCode::TEMPORARY_REDIRECT);
        resp.assert_header("location", "https://linkx.tr/docs");

        let challenge = app.get("/go/vip").await;
        challenge.assert_status(StatusCode::FORBIDDEN);
        challenge.assert_see("Password Required");

        let bad_post = app
            .post("/go/vip/verify")
            .json(serde_json::json!({"password": "nope"}))
            .await;
        bad_post.assert_status(StatusCode::FORBIDDEN);
        bad_post.assert_see("Invalid password.");

        let ok_post = app
            .post("/go/vip/verify")
            .json(serde_json::json!({"password": "rust-2026"}))
            .await;
        ok_post.assert_status(StatusCode::FOUND);
        ok_post.assert_header("location", "/go/vip");

        let unlocked = app.get("/go/vip").with_cookies_from(&ok_post).await;
        unlocked.assert_status(StatusCode::FOUND);
        unlocked.assert_header("location", "https://linkx.tr/vip-deck");
    }));
}
