//! Standalone Axum HTTP adapter (`links_router`) and `IntoResponse` conversion.

use std::sync::Arc;

use axum::Router;
use axum::body::Body;
use axum::extract::{Form, Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use serde::Deserialize;

use crate::engine::{ClickContext, ClickWorker, ResolutionOutcome};
use crate::error::LinkError;
use crate::manager::LinkManager;
use crate::pixel::render_password_challenge_html;

/// Shared state passed to [`links_router`].
#[derive(Debug, Clone)]
pub struct LinksRouterState {
    /// Short-link manager handling resolution and configuration.
    pub manager: Arc<LinkManager>,
    /// Asynchronous click worker recording clicks off the hot redirect path.
    pub worker: Arc<ClickWorker>,
}

impl LinksRouterState {
    /// Creates a [`LinksRouterState`] and spawns a background [`ClickWorker`].
    #[must_use]
    pub fn new(manager: Arc<LinkManager>) -> Self {
        let worker = Arc::new(ClickWorker::spawn(Arc::clone(manager.redirection())));
        Self { manager, worker }
    }
}

impl IntoResponse for ResolutionOutcome {
    fn into_response(self) -> Response {
        self.into_http_response().map(Body::from)
    }
}

/// Form payload submitted to `POST /{prefix}/{slug}/verify`.
#[derive(Debug, Deserialize)]
pub struct VerifyPasswordForm {
    /// Submitted plaintext password.
    pub password: String,
}

/// Builds an [`axum::Router`] mounting `GET /{prefix}/{slug}` and `POST /{prefix}/{slug}/verify`.
pub fn links_router(state: LinksRouterState) -> Router {
    let prefix = state.manager.config().prefix.trim_matches('/');
    let (redirect_path, verify_path) = if prefix.is_empty() {
        ("/{slug}".to_owned(), "/{slug}/verify".to_owned())
    } else {
        (
            format!("/{prefix}/{{slug}}"),
            format!("/{prefix}/{{slug}}/verify"),
        )
    };

    Router::new()
        .route(&redirect_path, get(axum_redirect_handler))
        .route(&verify_path, post(axum_verify_password_handler))
        .with_state(state)
}

async fn axum_redirect_handler(
    Path(slug): Path<String>,
    State(state): State<LinksRouterState>,
    headers: HeaderMap,
    uri: Uri,
) -> Response {
    let cached = match state.manager.redirection().resolve_by_slug(&slug, None) {
        Ok(c) => c,
        Err(err) => return link_error_response(&err),
    };

    let session_key = state
        .manager
        .redirection()
        .password_session_key(&cached.uuid);
    let authed = has_auth_cookie(&headers, &session_key);
    let ctx = build_click_context(&headers, &uri, authed);

    match state
        .manager
        .redirection()
        .resolve_cached_redirect(&cached, &ctx)
    {
        Ok((outcome, pending)) => {
            if let Some(click) = pending
                && state.worker.dispatch(click.clone()).is_err()
            {
                let _ = state.manager.redirection().ingest_click(&click);
            }
            outcome.into_response()
        }
        Err(err) => link_error_response(&err),
    }
}

async fn axum_verify_password_handler(
    Path(slug): Path<String>,
    State(state): State<LinksRouterState>,
    Form(form): Form<VerifyPasswordForm>,
) -> Response {
    let engine = state.manager.redirection();
    match engine.verify_password_for_slug(&slug, None, &form.password) {
        Ok(cached) => {
            let cookie_name = engine.password_session_key(&cached.uuid);
            let location = state.manager.short_url(&slug);
            let mut resp = Response::new(Body::empty());
            *resp.status_mut() = StatusCode::FOUND;
            if let Ok(loc) = HeaderValue::from_str(&location) {
                resp.headers_mut().insert(header::LOCATION, loc);
            }
            let cookie_val = format!("{cookie_name}=1; Path=/; HttpOnly; SameSite=Lax");
            if let Ok(cookie) = HeaderValue::from_str(&cookie_val) {
                resp.headers_mut().insert(header::SET_COOKIE, cookie);
            }
            resp
        }
        Err(LinkError::InvalidPassword) => {
            let action = engine.verify_action_url(&slug);
            let html =
                render_password_challenge_html(&slug, &action, Some("Invalid password."), None);
            let mut resp = Response::new(Body::from(html));
            *resp.status_mut() = StatusCode::FORBIDDEN;
            resp.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("text/html; charset=utf-8"),
            );
            resp
        }
        Err(err) => link_error_response(&err),
    }
}

fn build_click_context(headers: &HeaderMap, uri: &Uri, authed: bool) -> ClickContext {
    let user_agent = headers
        .get(header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let referrer = headers
        .get(header::REFERER)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned);
    let ip_address = headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|raw| raw.split(',').next())
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_owned);

    ClickContext {
        ip_address,
        headers: headers.clone(),
        user_agent,
        referrer,
        query_string: uri.query().map(str::to_owned),
        is_session_authenticated: authed,
        csrf_token: None,
        timestamp: None,
    }
}

fn has_auth_cookie(headers: &HeaderMap, key: &str) -> bool {
    let Some(raw) = headers.get(header::COOKIE).and_then(|v| v.to_str().ok()) else {
        return false;
    };
    raw.split(';')
        .filter_map(|pair| pair.trim().split_once('='))
        .any(|(name, val)| name.trim() == key && val.trim() == "1")
}

fn link_error_response(err: &LinkError) -> Response {
    let status =
        StatusCode::from_u16(err.http_status()).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR);
    let mut resp = Response::new(Body::from(err.to_string()));
    *resp.status_mut() = status;
    resp
}
