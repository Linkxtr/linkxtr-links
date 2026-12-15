//! Laravel for Rust integration: [`LinksServiceProvider`], HTTP [`IntoResponse`], and
//! `laravel::session` password gate routes.

use std::path::PathBuf;
use std::sync::Arc;

use laravel::config::{Config, Env};
use laravel::container::{Inject, Registrar};
use laravel::foundation::ServiceProvider;
use laravel::http::{IntoResponse, Redirect, Request, Response, StatusCode, header};
use laravel::routing::Params;
use laravel::session::Session;

use crate::config::{GeoDriver, LinksConfig};
use crate::engine::{ClickContext, ClickWorker, ResolutionOutcome};
use crate::enums::RedirectType;
use crate::error::LinkError;
use crate::manager::LinkManager;
use crate::pixel::render_password_challenge_html;
use crate::store::{InMemoryStore, LinkStore};

/// Laravel for Rust service provider configuring [`LinksConfig`], [`LinkStore`],
/// [`LinkManager`], [`ClickWorker`], and optional public redirect routes.
#[derive(Debug, Default, Clone, Copy)]
pub struct LinksServiceProvider;

impl ServiceProvider for LinksServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        let mut cfg = LinksConfig::default();

        if let Some(enabled) = env.get::<bool>("LARAVEL_LINKS_ROUTES_ENABLED") {
            cfg.routes_enabled = enabled;
        }
        if let Some(prefix) = env.get::<String>("LARAVEL_LINKS_PREFIX") {
            cfg.prefix = prefix;
        }
        if let Some(domain) = env.get::<String>("LARAVEL_LINKS_DOMAIN")
            && !domain.trim().is_empty()
        {
            cfg.domain = Some(domain);
        }
        if let Some(code) = env.get::<u16>("LARAVEL_LINKS_DEFAULT_REDIRECT_TYPE")
            && let Ok(rt) = RedirectType::from_u16(code)
        {
            cfg.default_redirect_type = rt;
        }
        if let Some(col) = env.get::<String>("LARAVEL_LINKS_TENANCY_COLUMN")
            && !col.trim().is_empty()
        {
            cfg.tenancy.column = col;
        }
        if let Some(owner_enabled) = env.get::<bool>("LARAVEL_LINKS_OWNER_ENABLED") {
            cfg.tenancy.owner_enabled = owner_enabled;
        }
        if let Some(raw_driver) = env.get::<String>("LARAVEL_LINKS_GEO_DRIVER")
            && let Ok(driver) = raw_driver.parse::<GeoDriver>()
        {
            cfg.geo.driver = driver;
        }
        if let Some(path) = env.get::<String>("LARAVEL_LINKS_MAXMIND_DATABASE_PATH")
            && !path.trim().is_empty()
        {
            cfg.geo.maxmind_database_path = Some(PathBuf::from(path));
        }
        if let Some(delay_ms) = env.get::<u64>("LARAVEL_LINKS_PIXEL_DELAY_MS") {
            cfg.pixels.delay_ms = delay_ms;
        }
        if let Some(allow_custom) = env.get::<bool>("LARAVEL_LINKS_ALLOW_CUSTOM_SCRIPTS") {
            cfg.pixels.allow_custom_scripts = allow_custom;
        }
        if let Some(cache_enabled) = env.get::<bool>("LARAVEL_LINKS_CACHE_ENABLED") {
            cfg.cache.enabled = cache_enabled;
        }
        if let Some(cache_store) = env.get::<String>("LARAVEL_LINKS_CACHE_STORE")
            && !cache_store.trim().is_empty()
        {
            cfg.cache.store = Some(cache_store);
        }
        if let Some(cache_prefix) = env.get::<String>("LARAVEL_LINKS_CACHE_PREFIX")
            && !cache_prefix.trim().is_empty()
        {
            cfg.cache.prefix = cache_prefix;
        }
        if let Some(cache_ttl) = env.get::<u64>("LARAVEL_LINKS_CACHE_TTL") {
            cfg.cache.ttl_seconds = cache_ttl;
        }
        let salt = env
            .get::<String>("LARAVEL_LINKS_IP_HASH_SALT")
            .filter(|s| !s.trim().is_empty())
            .or_else(|| {
                env.get::<String>("APP_KEY")
                    .filter(|s| !s.trim().is_empty())
            });
        cfg.privacy.ip_hash_salt = salt;

        if let Some(qr_param) = env.get::<String>("LARAVEL_LINKS_QR_QUERY_PARAM")
            && !qr_param.trim().is_empty()
        {
            cfg.tracking.qr_query_param = qr_param;
        }
        if let Some(qr_val) = env.get::<String>("LARAVEL_LINKS_QR_QUERY_VALUE")
            && !qr_val.trim().is_empty()
        {
            cfg.tracking.qr_query_value = qr_val;
        }

        config.set(cfg);
    }

    fn register(&self, app: &mut Registrar) {
        let links_cfg = app.config().section::<LinksConfig>().clone();

        app.singleton_as::<dyn LinkStore, _, _>(|app| async move {
            #[cfg(feature = "sqlite")]
            {
                let cfg = app.config().section::<LinksConfig>().clone();
                let _ = cfg;
                let store = crate::store::SqliteLinkStore::in_memory()
                    .map_err(|err| laravel::Error::msg(err.to_string()))?;
                let trait_obj: Arc<dyn LinkStore> = Arc::new(store);
                Ok(trait_obj)
            }
            #[cfg(not(feature = "sqlite"))]
            {
                let _ = app;
                let trait_obj: Arc<dyn LinkStore> = Arc::new(InMemoryStore::new());
                Ok(trait_obj)
            }
        });

        app.singleton(|app| async move {
            let cfg = app.config().section::<LinksConfig>().clone();
            let store: Arc<dyn LinkStore> = app.resolve().await?;
            Ok(LinkManager::from_config(cfg, store))
        });

        app.singleton(|app| async move {
            let manager: Arc<LinkManager> = app.resolve().await?;
            Ok(ClickWorker::spawn(Arc::clone(manager.redirection())))
        });

        if links_cfg.routes_enabled {
            let prefix = links_cfg.prefix.trim_matches('/').to_owned();
            let (redirect_uri, verify_uri) = if prefix.is_empty() {
                ("/{slug}".to_owned(), "/{slug}/verify".to_owned())
            } else {
                (
                    format!("/{prefix}/{{slug}}"),
                    format!("/{prefix}/{{slug}}/verify"),
                )
            };

            app.routing().web(move |route| {
                route.get(&redirect_uri, redirect_handler);
                route.post(&verify_uri, verify_password_handler);
            });
        }
    }
}

impl IntoResponse for ResolutionOutcome {
    fn into_response(self) -> Response {
        match self {
            Self::Redirect { status, location } => Redirect::to(location)
                .status(status.as_u16())
                .into_response(),
            Self::PixelBridge { status, html, .. }
            | Self::PasswordChallenge { status, html, .. } => Response::new(html)
                .with_status(status)
                .with_header(header::CONTENT_TYPE, "text/html; charset=utf-8"),
        }
    }
}

#[laravel::input]
#[validate(anyone)]
struct PasswordVerifyInput {
    password: String,
}

async fn redirect_handler(
    Params(slug): Params<String>,
    manager: Inject<LinkManager>,
    worker: Inject<ClickWorker>,
    session: Session,
    request: Request,
) -> laravel::Result<Response> {
    let cached = manager
        .redirection()
        .resolve_by_slug(&slug, None)
        .map_err(map_link_error)?;

    let session_key = manager.redirection().password_session_key(&cached.uuid);
    let authed = session.get::<bool>(&session_key).unwrap_or(false);

    let ctx = ClickContext {
        ip_address: Some(request.ip().to_string()),
        headers: request.headers().clone(),
        user_agent: request.header(header::USER_AGENT).map(str::to_owned),
        referrer: request.header(header::REFERER).map(str::to_owned),
        query_string: request.uri().query().map(str::to_owned),
        is_session_authenticated: authed,
        csrf_token: Some(session.token()),
        timestamp: None,
    };

    let (outcome, pending) = manager
        .redirection()
        .resolve_cached_redirect(&cached, &ctx)
        .map_err(map_link_error)?;

    if let Some(click) = pending
        && worker.dispatch(click.clone()).is_err()
    {
        let _ = manager.redirection().ingest_click(&click);
    }

    Ok(outcome.into_response())
}

async fn verify_password_handler(
    Params(slug): Params<String>,
    manager: Inject<LinkManager>,
    session: Session,
    request: Request,
) -> laravel::Result<Response> {
    let input: PasswordVerifyInput = match request.parse() {
        Ok(parsed) => parsed,
        Err(_) => {
            let action = manager.redirection().verify_action_url(&slug);
            let html = render_password_challenge_html(
                &slug,
                &action,
                Some("Invalid password."),
                Some(&session.token()),
            );
            return Ok(Response::new(html)
                .with_status(StatusCode::FORBIDDEN)
                .with_header(header::CONTENT_TYPE, "text/html; charset=utf-8"));
        }
    };

    match manager
        .redirection()
        .verify_password_for_slug(&slug, None, &input.password)
    {
        Ok(cached) => {
            let key = manager.redirection().password_session_key(&cached.uuid);
            session.put(&key, true);
            Ok(Redirect::to(manager.short_url(&slug)).into_response())
        }
        Err(LinkError::InvalidPassword) => {
            let action = manager.redirection().verify_action_url(&slug);
            let html = render_password_challenge_html(
                &slug,
                &action,
                Some("Invalid password."),
                Some(&session.token()),
            );
            Ok(Response::new(html)
                .with_status(StatusCode::FORBIDDEN)
                .with_header(header::CONTENT_TYPE, "text/html; charset=utf-8"))
        }
        Err(err) => Err(map_link_error(err)),
    }
}

fn map_link_error(err: LinkError) -> laravel::Error {
    laravel::abort_with(
        StatusCode::from_u16(err.http_status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
        err.to_string(),
    )
}

#[allow(dead_code)]
fn _ensure_in_memory_store_available() -> InMemoryStore {
    InMemoryStore::new()
}
