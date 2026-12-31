//! HTTP routes: authentication, media streaming, danmaku, thumbnails, feed, likes, and administration.


mod admin;
mod session;
mod brand;
mod content;
mod media;

use crate::auth;

use crate::pipeline;

use crate::config::Config;

use crate::db::{media_rank, User, VideoRow};

use crate::presence;
use crate::scan::ass_for;

use crate::state::AppState;

use crate::subs;

use crate::transcode;

use axum::body::Body;

use axum::extract::{ConnectInfo, FromRequest, FromRequestParts, Path as AxPath, Query, Request as AxRequest, State};

use axum::http::request::Parts;

use axum::http::{header, HeaderMap, HeaderValue, StatusCode};

use axum::response::{IntoResponse, Response};

use axum::routing::{get, post, put};

use axum::{Json, Router};

use base64::Engine as _;

use serde::de::DeserializeOwned;

use serde::{Deserialize, Serialize};

use serde_json::json;

use std::net::SocketAddr;

use std::path::{Path as StdPath, PathBuf};

use std::sync::Arc;

use std::time::{Duration, Instant};

use tokio::io::AsyncSeekExt;

use tower_http::services::ServeDir;
use admin::*;
use brand::*;
use content::*;
use media::*;
use session::*;

/// Query extractor that returns JSON errors instead of axum's plain-text 400.
struct ApiQuery<T>(T);

impl<S, T> FromRequestParts<S> for ApiQuery<T>
where
    S: Send + Sync,
    T: DeserializeOwned,
{
    type Rejection = Response;
    async fn from_request_parts(parts: &mut Parts, state: &S) -> Result<Self, Self::Rejection> {
        match Query::<T>::from_request_parts(parts, state).await {
            Ok(Query(v)) => Ok(ApiQuery(v)),
            Err(_) => Err((StatusCode::BAD_REQUEST, Json(json!({ "error": "请求参数不合法" }))).into_response()),
        }
    }
}

/// JSON body extractor that returns JSON errors instead of axum's plain-text 400.
struct ApiJson<T>(T);

impl<S, T> FromRequest<S> for ApiJson<T>
where
    S: Send + Sync,
    T: DeserializeOwned,
{
    type Rejection = Response;
    async fn from_request(req: AxRequest, state: &S) -> Result<Self, Self::Rejection> {
        match Json::<T>::from_request(req, state).await {
            Ok(Json(v)) => Ok(ApiJson(v)),
            Err(_) => Err((StatusCode::BAD_REQUEST, Json(json!({ "error": "请求体格式不正确" }))).into_response()),
        }
    }
}

/// Client IP: connection address by default; with `server.trust_proxy = true`, uses the first X-Forwarded-For address.
fn client_ip(st: &AppState, h: &HeaderMap, addr: SocketAddr) -> String {
    if st.config().server.trust_proxy {
        // Only the right-most hop is trustworthy: it is the address our reverse proxy appended,
        // while everything to its left came from the client and can be forged.
        if let Some(v) = h.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
            if let Some(last) = v.split(',').map(str::trim).rfind(|s| !s.is_empty()) {
                return last.to_string();
            }
        }
        if let Some(v) = h.get("x-real-ip").and_then(|v| v.to_str().ok()) {
            let t = v.trim();
            if !t.is_empty() {
                return t.to_string();
            }
        }
    }
    addr.ip().to_string()
}

/// Public wrapper used by main() during graceful shutdown.
///
/// The total budget is kept short: the HTTP drain grace and this call must together stay below
/// supervisord's `stopwaitsecs` (10 s by default), otherwise the process is SIGKILLed before the
/// WAL checkpoint runs.
pub async fn stop_pipeline_for_shutdown(st: &Arc<AppState>) {
    stop_pipeline_within(st, Duration::from_secs(4)).await;
}

/// Cancels the running pipeline (if any) and waits briefly until it stops.
/// Saving settings or changing libraries never starts a scan by itself; the administrator
/// triggers scans manually with the "扫描媒体库" button (or the idle auto scan runs when enabled).
async fn stop_pipeline(st: &Arc<AppState>) {
    stop_pipeline_within(st, Duration::from_secs(15)).await;
}

/// Cancels the pipeline and waits at most `budget` in total (cancel propagation + thread join).
async fn stop_pipeline_within(st: &Arc<AppState>, budget: Duration) {
    let deadline = tokio::time::Instant::now() + budget;
    st.pipeline.cancel_flag().store(true, std::sync::atomic::Ordering::SeqCst);
    // The `running` flag is cleared just before the thread returns; join it so that no database or
    // file write can overlap with the caller's next operation (config replace, shutdown, ...).
    let ps = Arc::clone(&st.pipeline);
    let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
    let joined =
        tokio::task::spawn_blocking(move || ps.wait_stopped(remaining))
            .await
            .unwrap_or(false);
    if !joined {
        tracing::warn!("流水线线程在 {:?} 内未退出，继续后续操作", budget);
    }
}

pub fn app(state: Arc<AppState>) -> Router {
    // Map /static/* to web/static/.
    let web = ServeDir::new(state.web_dir.join("static")).append_index_html_on_directories(false);
    Router::new()
        // ---- Pages / PWA / branding ----
        .route("/", get(index))
        .route("/healthz", get(healthz))
        // The service worker must live at the site root (its scope is the whole app), and browsers
        // probe /favicon.ico directly: serving both here is what makes the PWA installable.
        .route("/sw.js", get(serve_sw))
        .route("/favicon.ico", get(serve_favicon))
        .route("/manifest.webmanifest", get(serve_manifest))
        .route("/brand/logo.png", get(serve_brand_logo))
        .route("/brand/icon-192.png", get(serve_brand_icon_192))
        .route("/brand/icon-512.png", get(serve_brand_icon_512))
        .nest_service("/static", web)
        // ---- Sessions ----
        .route("/api/me", get(api_me))
        .route("/api/login", post(api_login))
        .route("/api/register", post(api_register))
        .route("/api/logout", post(api_logout))
        .route("/api/password", post(api_change_password))
        // ---- Content ----
        .route("/api/libraries", get(api_libraries))
        .route("/api/feed", get(api_feed))
        .route("/api/folders", get(api_folders))
        .route("/api/category", get(api_category))
        .route("/api/search", get(api_search))
        .route("/api/likes", get(api_likes))
        .route("/api/likes/delete", post(api_likes_delete))
        .route("/api/history", get(api_history))
        .route("/api/history/delete", post(api_history_delete))
        .route("/api/like", post(api_like))
        .route("/api/view", post(api_view))
        .route("/api/prefs", get(api_prefs_get).put(api_prefs_put))
        .route("/api/announcement", get(api_announcement))
        .route("/api/presence", post(api_presence))
        .route("/api/pipeline", get(api_pipeline))
        // ---- Media ----
        .route("/api/media/{id}", get(api_media_one))
        .route("/api/video/{id}", get(stream_video))
        .route("/api/poster/{id}", get(get_poster))
        .route("/api/ass/{id}", get(get_ass))
        .route("/api/sub/{id}/{idx}", get(get_sub))
        .route("/api/progress", post(api_progress))
        // ---- Administration ----
        .route("/api/admin/scan", post(api_admin_scan))
        .route("/api/admin/scan/status", get(api_admin_scan_status))
        .route("/api/admin/logs", get(api_admin_logs).delete(api_admin_logs_clear))
        .route("/api/admin/activity", get(api_admin_activity).delete(api_admin_activity_clear))
        .route("/api/admin/log-limit", put(api_admin_log_limit))
        .route("/api/admin/logging", put(api_admin_logging_put))
        .route("/api/admin/libraries", get(api_admin_libraries).post(api_admin_library_add))
        .route("/api/admin/libraries/{id}", put(api_admin_library_update).delete(api_admin_library_delete))
        .route("/api/admin/users/create", post(api_admin_user_create))
        .route("/api/admin/users/password", post(api_admin_user_password))
        .route("/api/admin/server", put(api_admin_server_put))
        .route("/api/admin/users", get(api_admin_users))
        .route("/api/admin/users/role", put(api_admin_set_role))
        .route("/api/admin/stats", get(api_admin_stats))
        .route("/api/admin/problems", get(api_admin_problems))
        .route(
            "/api/admin/thumbnails/status",
            get(api_admin_thumbnails_status),
        )
        .route("/api/admin/settings", get(api_admin_settings))
        .route("/api/admin/announcement", put(api_admin_announcement))
        .route("/api/admin/maintenance", put(api_admin_maintenance))
        .route("/api/admin/registration", put(api_admin_registration_put))
        .route("/api/admin/splash", put(api_admin_splash_put))
        .route("/api/admin/users/delete", post(api_admin_user_delete))
        .route("/api/admin/branding", get(api_admin_branding_get).put(api_admin_branding_put))
        .route("/api/admin/branding/reset", post(api_admin_branding_reset))
        .route("/api/admin/restart", post(api_admin_restart))
        .route("/api/admin/shutdown", post(api_admin_shutdown))
        .route("/api/admin/custom-button", put(api_admin_custom_button_put))
        // Global API guard rails. Order matters: these wrap every route, so streaming routes are
        // exempted inside the limiter rather than relying on layer order.
        .layer(axum::extract::DefaultBodyLimit::max(2 * 1024 * 1024))
        .layer(tower_http::timeout::TimeoutLayer::with_status_code(
            StatusCode::REQUEST_TIMEOUT,
            Duration::from_secs(30),
        ))
        .layer(axum::middleware::from_fn_with_state(state.clone(), global_rate_mw))
        .layer(axum::middleware::from_fn(static_cache_mw))
        .layer(axum::middleware::from_fn_with_state(state.clone(), maintenance_mw))
        .layer(axum::middleware::from_fn_with_state(state.clone(), admin_guard_mw))
        .layer(axum::middleware::from_fn(access_log_mw))
        // Outermost layer so 4xx/5xx and streamed responses carry the headers too.
        .layer(axum::middleware::from_fn(security_headers_mw))
        .with_state(state)
}

/// Serves the service worker from the site root with `Service-Worker-Allowed: /` so a single file
/// controls every page instead of only its own directory.
async fn serve_sw(State(st): State<Arc<AppState>>) -> Response {
    match tokio::fs::read(st.web_dir.join("static").join("sw.js")).await {
        Ok(bytes) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, HeaderValue::from_static("text/javascript; charset=utf-8")),
                (header::CACHE_CONTROL, HeaderValue::from_static("no-cache")),
                (
                    header::HeaderName::from_static("service-worker-allowed"),
                    HeaderValue::from_static("/"),
                ),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn serve_favicon() -> Response {
    ([(header::LOCATION, "/static/icons/icon.svg")], StatusCode::FOUND).into_response()
}

/// Marker type: the admin user verified by [`admin_guard_mw`]. Handlers read it via
/// [`require_admin`] instead of issuing a second session lookup per request.
#[derive(Clone)]
pub(crate) struct VerifiedAdmin(pub User);

/// Defence in depth for the admin API: every `/api/admin/*` request is checked here, so a handler
/// that forgets its own `require_admin` call can no longer expose an admin action. The verified
/// user is stored in the request extensions so `require_admin` reuses it without a second
/// database round-trip.
async fn admin_guard_mw(
    State(st): State<Arc<AppState>>,
    mut req: AxRequest,
    next: axum::middleware::Next,
) -> Response {
    if req.uri().path().starts_with("/api/admin/") {
        match current_user(&st, req.headers()).await {
            Some(u) if auth::is_admin(&u) => {
                req.extensions_mut().insert(VerifiedAdmin(u));
            }
            Some(_) => {
                return (StatusCode::FORBIDDEN, Json(json!({ "error": "需要管理员权限" }))).into_response();
            }
            None => {
                return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "请先登录" }))).into_response();
            }
        }
    }
    next.run(req).await
}

/// Structured access log: method, path, status, duration (skips /static and /healthz).
async fn access_log_mw(req: AxRequest, next: axum::middleware::Next) -> Response {
    let method = req.method().clone();
    let path = req.uri().path().to_string();
    let started = Instant::now();
    let res = next.run(req).await;
    if !path.starts_with("/static") && path != "/healthz" {
        tracing::info!(
            target: "access",
            "{} {} -> {} ({} ms)",
            method,
            path,
            res.status().as_u16(),
            started.elapsed().as_millis()
        );
    }
    res
}

async fn healthz(State(st): State<Arc<AppState>>) -> Response {
    // Readiness, not just liveness: a wedged or read-only database must show up here so a
    // monitor (or supervisor restart loop) can act instead of a permanent "ok".
    let probe = st.db_blocking(|db| Ok((db.ping(), db.get_setting("maintenance").ok().flatten()))).await.unwrap_or((false, None));
    let (db_ok, maint_setting) = probe;
    let maintenance = maint_setting.as_deref() == Some("1");
    let status = if !db_ok { "degraded" } else if maintenance { "maintenance" } else { "ok" };
    let code = if db_ok { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE };
    (
        code,
        Json(json!({
            "ok": db_ok,
            "status": status,
            "db": db_ok,
            "maintenance": maintenance,
            "version": env!("CARGO_PKG_VERSION"),
        })),
    )
        .into_response()
}

/// Maintenance mode: non-administrators may only use authentication endpoints and /api/me; other APIs return 503.
async fn maintenance_mw(
    State(st): State<Arc<AppState>>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let path = req.uri().path().to_string();
    if !path.starts_with("/api/") {
        return next.run(req).await;
    }
    let on = st
        .db_blocking(|db| Ok(db.get_setting("maintenance").ok().flatten().as_deref() == Some("1")))
        .await
        .unwrap_or(false);
    if !on {
        return next.run(req).await;
    }
    if path == "/api/me" || path == "/api/login" || path == "/api/logout" || path == "/api/presence" || path == "/api/pipeline" {
        return next.run(req).await;
    }
    if let Some(u) = current_user(&st, req.headers()).await {
        if auth::is_admin(&u) {
            return next.run(req).await;
        }
    }
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(json!({ "error": "服务器维护中，请稍后再试", "maintenance": true })),
    )
        .into_response()
}

/// Baseline security headers for every response (pages, APIs, media streams).
async fn security_headers_mw(req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    h.insert(header::REFERRER_POLICY, HeaderValue::from_static("no-referrer"));
    h.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            // Note: no `'unsafe-inline'` on script-src — the pages load only external /static/*.js.
            "default-src 'self'; img-src 'self' data: blob:; media-src 'self' blob:; \
             style-src 'self' 'unsafe-inline'; script-src 'self'; \
             connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'self'",
        ),
    );
    res
}

/// Require revalidation of pages and static assets so new releases are picked up immediately.
async fn static_cache_mw(req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let path = req.uri().path().to_string();
    let mut res = next.run(req).await;
    if path == "/" || path.starts_with("/static/") {
        res.headers_mut().insert(header::CACHE_CONTROL, axum::http::HeaderValue::from_static("no-cache"));
    }
    res
}

/// Logs the underlying error and returns a generic 500 so internal details (paths, SQL text)
/// never reach the client.
pub(super) fn internal_error(err: impl std::fmt::Display) -> Response {
    tracing::error!("请求处理失败: {err}");
    (
        StatusCode::INTERNAL_SERVER_ERROR,
        Json(json!({ "error": "服务器内部错误" })),
    )
        .into_response()
}

async fn current_user(st: &AppState, h: &HeaderMap) -> Option<User> {
    let cookie = h.get(header::COOKIE).and_then(|v| v.to_str().ok()).map(|s| s.to_string());
    let bearer = h
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "))
        .map(|s| s.to_string());
    st.db_blocking(move |db| Ok(auth::resolve_user(db, cookie.as_deref(), bearer.as_deref())))
        .await
        .ok()
        .flatten()
}

fn session_cookie(token: &str) -> String {
    format!(
        "{}={}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}",
        auth::SESSION_COOKIE,
        token,
        30 * 24 * 3600
    )
}

#[derive(Serialize, Clone)]
struct SubDto {
    /// Index within the subs array (for /api/ass/{id}?track=N and /api/sub/{id}/{N}).
    idx: usize,
    kind: String,
    label: String,
    /// Byte size of the sidecar; the player shows the richest track (largest) by default.
    size: u64,
}

#[derive(Serialize)]
struct VideoDto {
    id: i64,
    library_id: String,
    library_name: String,
    folder: String,
    title: String,
    size: i64,
    has_ass: bool,
    has_poster: bool,
    /// Video codec from the scan probe (e.g. h264, hevc); omitted until probed.
    #[serde(skip_serializing_if = "String::is_empty")]
    vcodec: String,
    /// Audio codec from the scan probe; omitted when unknown or absent.
    #[serde(skip_serializing_if = "String::is_empty")]
    acodec: String,
    /// Coded width/height from the scan probe (0 until probed).
    width: i64,
    height: i64,
    /// Subtitle/danmaku tracks (ass, srt, vtt); omitted when none exist.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    subs: Vec<SubDto>,
    /// On-demand transcoding required (container not directly playable and transcoding enabled).
    needs_transcode: bool,
    /// Resume position in seconds for this user; omitted when none exists or anonymous.
    #[serde(skip_serializing_if = "Option::is_none")]
    position: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    viewed_at: Option<String>,
}

fn strip_ext(name: &str) -> String {
    let stem = match name.rsplit_once('.') {
        Some((stem, ext)) if ext.len() <= 5 => stem.to_string(),
        _ => name.to_string(),
    };
    // Converted copies keep a ".transcoded" marker on disk; the catalogue shows the clean title.
    stem.strip_suffix(".transcoded").map(|s| s.to_string()).unwrap_or(stem)
}

fn to_dto(cfg: &Config, v: VideoRow) -> VideoDto {
    let library = cfg.libraries.iter().find(|l| l.id == v.library_id);
    let library_name = library.map(|l| l.name.clone()).unwrap_or_else(|| v.library_id.clone());
    let tracks = subs::parse_subs(&v.subs);
    let tracks_json: Vec<SubDto> = tracks
        .iter()
        .enumerate()
        .map(|(idx, t)| SubDto {
            idx,
            kind: t.kind.clone(),
            label: t.label.clone(),
            // Size is filled in by the scanner. Never stat the sidecar here: this runs once per
            // item on every catalog request, and touching the media disk from a list request
            // wakes a spinning drive for nothing. Rows indexed before sizes existed simply carry
            // 0 until the next scan refreshes them.
            size: t.size,
        })
        .collect();
    let needs_transcode = transcode::needs_transcode(&v.rel_path, &v.vcodec, &v.acodec);
    VideoDto {
        id: v.id,
        library_id: v.library_id,
        library_name,
        folder: v.folder,
        title: strip_ext(&v.file_name),
        size: v.size,
        has_ass: v.has_ass,
        has_poster: v.thumb_ready,
        vcodec: v.vcodec,
        acodec: v.acodec,
        width: v.width,
        height: v.height,
        subs: tracks_json,
        needs_transcode,
        position: None,
        viewed_at: None,
    }
}

/// Injects the current user's resume position into a batch of VideoDto values (nonzero, non-trailing only).
async fn fill_progress(st: &AppState, user: Option<&User>, list: &mut [VideoDto]) {
    let Some(user) = user else { return };
    let ids: Vec<i64> = list.iter().map(|d| d.id).collect();
    let uid = user.id;
    let Ok(map) = st.db_blocking(move |db| db.progress_map(uid, &ids)).await else { return };
    for d in list.iter_mut() {
        if let Some((pos, dur)) = map.get(&d.id) {
            if *pos > 0.0 && (*dur <= 0.0 || *pos < *dur - 2.0) {
                d.position = Some(*pos);
            }
        }
    }
}

async fn index(State(st): State<Arc<AppState>>) -> Response {
    let web = st.web_dir.join("index.html");
    match tokio::fs::read(&web).await {
        Ok(bytes) => Response::builder()
            .header(header::CONTENT_TYPE, "text/html; charset=utf-8")
            .body(Body::from(bytes))
            .unwrap(),
        Err(_) => (StatusCode::NOT_FOUND, "index.html 缺失").into_response(),
    }
}

/// Simple in-memory per-key sliding window limiter: allows max attempts per window.
fn rate_allow(st: &AppState, key: &str, max: usize, window_secs: i64) -> bool {
    st.rate.allow(key, max, window_secs, chrono::Utc::now().timestamp())
}

/// Coarse per-IP limit for the whole API: 600 requests/minute per address.
///
/// Media routes are exempt on purpose: one feed page legitimately opens dozens of posters, and a
/// video player issues range requests on every seek — throttling those would look like a broken
/// player, not like protection.
async fn global_rate_mw(
    State(st): State<Arc<AppState>>,
    req: AxRequest,
    next: axum::middleware::Next,
) -> Response {
    let path = req.uri().path();
    let exempt = path.starts_with("/api/video/")
        || path.starts_with("/api/poster/")
        || path.starts_with("/api/ass/")
        || path.starts_with("/api/sub/")
        || path == "/healthz";
    if path.starts_with("/api/") && !exempt {
        let addr = req
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map(|c| c.0)
            .unwrap_or_else(|| SocketAddr::from(([0, 0, 0, 0], 0)));
        let key = format!("g:{}", client_ip(&st, req.headers(), addr));
        if !rate_allow(&st, &key, 600, 60) {
            return too_many_requests();
        }
    }
    next.run(req).await
}

fn too_many_requests() -> Response {
    (StatusCode::TOO_MANY_REQUESTS, Json(json!({ "error": "请求过于频繁，请稍后再试" }))).into_response()
}

/// Extractor for admin handlers: reuses the user verified by `admin_guard_mw` when present
/// (the normal path for /api/admin/* routes), otherwise performs the check itself. Handlers
/// that already call this therefore never do a second session lookup on admin routes.
pub(crate) struct AdminUser(pub User);

impl<S> FromRequestParts<S> for AdminUser
where
    S: Send + Sync,
{
    type Rejection = Response;
    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        if let Some(va) = parts.extensions.get::<VerifiedAdmin>() {
            return Ok(AdminUser(va.0.clone()));
        }
        let st = parts
            .extensions
            .get::<Arc<AppState>>()
            .cloned()
            .expect("AppState missing from extensions");
        match current_user(&st, &parts.headers).await {
            Some(u) if auth::is_admin(&u) => Ok(AdminUser(u)),
            Some(_) => Err((StatusCode::FORBIDDEN, Json(json!({ "error": "需要管理员权限" }))).into_response()),
            None => Err((StatusCode::UNAUTHORIZED, Json(json!({ "error": "请先登录" }))).into_response()),
        }
    }
}

/// Handler-side guard kept for call sites outside /api/admin/*; on admin routes it resolves
/// from the middleware-verified user with no extra database access.
async fn require_admin(st: &AppState, h: &HeaderMap) -> Result<User, Response> {
    match current_user(st, h).await {
        Some(u) if auth::is_admin(&u) => Ok(u),
        Some(_) => Err((StatusCode::FORBIDDEN, Json(json!({ "error": "需要管理员权限" }))).into_response()),
        None => Err((StatusCode::UNAUTHORIZED, Json(json!({ "error": "请先登录" }))).into_response()),
    }
}

#[cfg(test)]
mod tests {
    use super::parse_range;

    #[test]
    fn range_open_end() {
        assert_eq!(parse_range("bytes=0-", 100), Ok(Some((0, 99))));
        assert_eq!(parse_range("bytes=10-", 100), Ok(Some((10, 99))));
    }

    #[test]
    fn range_closed_and_clamped() {
        assert_eq!(parse_range("bytes=5-20", 100), Ok(Some((5, 20))));
        assert_eq!(parse_range("bytes=5-2000", 100), Ok(Some((5, 99))));
    }

    #[test]
    fn range_suffix() {
        assert_eq!(parse_range("bytes=-10", 100), Ok(Some((90, 99))));
        assert_eq!(parse_range("bytes=-1000", 100), Ok(Some((0, 99))));
        assert_eq!(parse_range("bytes=-", 100), Ok(None));
        assert_eq!(parse_range("bytes=-0", 100), Err(()));
    }

    #[test]
    fn range_unsatisfiable() {
        assert_eq!(parse_range("bytes=100-", 100), Err(()));
        assert_eq!(parse_range("bytes=100-50", 100), Err(()));
        assert_eq!(parse_range("bytes=50-40", 100), Err(()));
    }

    #[test]
    fn range_invalid_syntax_is_ignored() {
        assert_eq!(parse_range("items=0-5", 100), Ok(None));
        assert_eq!(parse_range("bytes=0-5,10-20", 100), Ok(None));
        assert_eq!(parse_range("bytes=abc-def", 100), Ok(None));
        assert_eq!(parse_range("bytes=5", 100), Ok(None));
    }
}
