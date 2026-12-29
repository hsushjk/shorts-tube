//! HTTP routes: authentication, media streaming, danmaku, thumbnails, feed, likes, and administration.


mod admin;
mod session;
mod brand;
mod content;
mod media;

use crate::auth;

use crate::config::Config;

use crate::db::{media_rank, User, VideoRow};

use crate::scan::{ass_for, ScanState};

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
        if let Some(v) = h.get("x-forwarded-for").and_then(|v| v.to_str().ok()) {
            if let Some(first) = v.split(',').next().map(|s| s.trim()).filter(|s| !s.is_empty()) {
                return first.to_string();
            }
        }
    }
    addr.ip().to_string()
}

/// Cancels and waits for an in-progress scan (up to about 3 seconds) so admin operations do not race with indexing.
async fn stop_scan(scan: &Arc<ScanState>) {
    if !scan.running.load(std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    scan.cancel.store(true, std::sync::atomic::Ordering::SeqCst);
    for _ in 0..120 {
        tokio::time::sleep(Duration::from_millis(25)).await;
        if !scan.running.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
    }
}

/// Stops conversion and any running scan, then starts a fresh scan. Conversion resumes when the scan
/// finishes; an in-flight ffmpeg process is terminated first so no work overlaps the index rewrite.
async fn rescan_after_change(st: &Arc<AppState>) {
    stop_scan(&st.scan).await;
    transcode::pause(st);
    let started = st.scan.spawn_scan(
        Arc::clone(&st.config()),
        st.db.clone(),
        st.data_dir.clone(),
        false,
    );
    if started {
        let st2 = Arc::clone(st);
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_millis(300)).await;
                if !st2.scan.is_running() {
                    transcode::resume(&st2);
                    break;
                }
            }
        });
    } else {
        transcode::resume(st);
    }
}

pub fn app(state: Arc<AppState>) -> Router {
    // Map /static/* to web/static/.
    let web = ServeDir::new(state.web_dir.join("static")).append_index_html_on_directories(false);
    Router::new()
        // ---- Pages / PWA / branding ----
        .route("/", get(index))
        .route("/healthz", get(healthz))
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
        // ---- Media ----
        .route("/api/media/{id}", get(api_media_one))
        .route("/api/video/{id}", get(stream_video))
        .route("/api/poster/{id}", get(get_poster))
        .route("/api/ass/{id}", get(get_ass))
        .route("/api/sub/{id}/{idx}", get(get_sub))
        .route("/api/progress", post(api_progress))
        // ---- Administration ----
        .route("/api/admin/scan", post(api_scan))
        .route("/api/admin/scan/status", get(api_scan_status))
        .route("/api/admin/libraries", get(api_admin_libraries).post(api_admin_library_add))
        .route("/api/admin/libraries/{id}", put(api_admin_library_update).delete(api_admin_library_delete))
        .route("/api/admin/users/create", post(api_admin_user_create))
        .route("/api/admin/users/password", post(api_admin_user_password))
        .route("/api/admin/server", put(api_admin_server_put))
        .route("/api/admin/users", get(api_admin_users))
        .route("/api/admin/users/role", put(api_admin_set_role))
        .route("/api/admin/stats", get(api_admin_stats))
        .route(
            "/api/admin/thumbnails/status",
            get(api_admin_thumbnails_status),
        )
        .route("/api/admin/transcode/retry", post(api_admin_transcode_retry))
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
        .layer(axum::middleware::from_fn(static_cache_mw))
        .layer(axum::middleware::from_fn_with_state(state.clone(), maintenance_mw))
        .layer(axum::middleware::from_fn(access_log_mw))
        .with_state(state)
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
    let maintenance = st.db.get_setting("maintenance").ok().flatten().as_deref() == Some("1");
    Json(json!({
        "ok": true,
        "status": if maintenance { "maintenance" } else { "ok" },
        "maintenance": maintenance,
        "version": env!("CARGO_PKG_VERSION"),
    }))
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
    let on = st.db.get_setting("maintenance").ok().flatten().as_deref() == Some("1");
    if !on {
        return next.run(req).await;
    }
    if path == "/api/me" || path == "/api/login" || path == "/api/logout" || path == "/api/presence" {
        return next.run(req).await;
    }
    if let Some(u) = current_user(&st, req.headers()) {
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

/// Require revalidation of pages and static assets so new releases are picked up immediately.
async fn static_cache_mw(req: axum::extract::Request, next: axum::middleware::Next) -> Response {
    let path = req.uri().path().to_string();
    let mut res = next.run(req).await;
    if path == "/" || path.starts_with("/static/") {
        res.headers_mut().insert(header::CACHE_CONTROL, axum::http::HeaderValue::from_static("no-cache"));
    }
    res
}

fn current_user(st: &AppState, h: &HeaderMap) -> Option<User> {
    let cookie = h.get(header::COOKIE).and_then(|v| v.to_str().ok());
    let bearer = h
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    auth::resolve_user(&st.db, cookie, bearer)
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
    let library_name = cfg
        .libraries
        .iter()
        .find(|l| l.id == v.library_id)
        .map(|l| l.name.clone())
        .unwrap_or_else(|| v.library_id.clone());
    let tracks = subs::parse_subs(&v.subs);
    let tracks_json: Vec<SubDto> = tracks
        .iter()
        .enumerate()
        .map(|(idx, t)| SubDto { idx, kind: t.kind.clone(), label: t.label.clone() })
        .collect();
    let needs_transcode = transcode::needs_transcode(cfg, &v.rel_path, &v.vcodec, &v.acodec);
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
fn fill_progress(st: &AppState, user: Option<&User>, list: &mut [VideoDto]) {
    let Some(user) = user else { return };
    let ids: Vec<i64> = list.iter().map(|d| d.id).collect();
    let Ok(map) = st.db.progress_map(user.id, &ids) else { return };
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
    let now = chrono::Utc::now().timestamp();
    let Ok(mut map) = st.rate.lock() else { return true };
    // Lazy cleanup: drop expired entries when the map grows beyond the cap; if still over the cap, clear it entirely.
    if map.len() > 2048 {
        map.retain(|_, v| v.iter().any(|t| now - *t <= window_secs));
        if map.len() > 2048 {
            map.clear();
        }
    }
    let entry = map.entry(key.to_string()).or_default();
    entry.retain(|t| now - *t < window_secs);
    if entry.len() >= max {
        return false;
    }
    entry.push(now);
    true
}

fn too_many_requests() -> Response {
    (StatusCode::TOO_MANY_REQUESTS, Json(json!({ "error": "请求过于频繁，请稍后再试" }))).into_response()
}

fn require_admin(st: &AppState, h: &HeaderMap) -> Result<User, Response> {
    match current_user(st, h) {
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
