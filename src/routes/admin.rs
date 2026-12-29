use super::*;


pub(super) async fn api_admin_settings(State(st): State<Arc<AppState>>, h: HeaderMap) -> Response {
    if let Err(r) = require_admin(&st, &h) {
        return r;
    }
    let announcement = st.db.get_setting("announcement").ok().flatten().unwrap_or_default();
    let maintenance = st.db.get_setting("maintenance").ok().flatten().as_deref() == Some("1");
    let maintenance_text = st.db.get_setting("maintenance_text").ok().flatten().unwrap_or_default();
    let registration_open = st.db.get_setting("registration_open").ok().flatten().as_deref() != Some("0");
    let splash = st.db.get_setting("splash").ok().flatten().as_deref() != Some("0");
    let cfg = st.config();
    let (pending, failed) = st.db.transcode_counts().unwrap_or((0, 0));
    Json(json!({
        "announcement": announcement,
        "maintenance": maintenance,
        "maintenance_text": maintenance_text,
        "registration_open": registration_open,
        "splash": splash,
        "host": cfg.server.host,
        "port": cfg.server.port,
        "trust_proxy": cfg.server.trust_proxy,
        "extensions": cfg.media.extensions,
        "transcode": cfg.media.transcode,
        "transcode_height": cfg.media.transcode_height,
        "transcode_mode": cfg.media.transcode_mode,
        "transcode_start": cfg.media.transcode_start,
        "transcode_end": cfg.media.transcode_end,
        "transcode_overwrite": cfg.media.transcode_overwrite,
        "transcode_pending": pending,
        "transcode_failed": failed,
        "tagline": cfg.branding.tagline,
        "custom_button": custom_button_json(&st),
        "scan": st.scan.snapshot(),
    }))
    .into_response()
}

#[derive(Deserialize)]
pub(super) struct AnnouncementReq {
    text: Option<String>,
}

pub(super) async fn api_admin_announcement(
    State(st): State<Arc<AppState>>,
    h: HeaderMap,
    ApiJson(req): ApiJson<AnnouncementReq>,
) -> Response {
    if let Err(r) = require_admin(&st, &h) {
        return r;
    }
    let text = req.text.unwrap_or_default();
    match st.db.set_setting("announcement", &text) {
        Ok(_) => Json(json!({ "ok": true, "text": text })).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct MaintenanceReq {
    on: bool,
    #[serde(default)]
    text: Option<String>,
}

pub(super) async fn api_admin_maintenance(
    State(st): State<Arc<AppState>>,
    h: HeaderMap,
    ApiJson(req): ApiJson<MaintenanceReq>,
) -> Response {
    if let Err(r) = require_admin(&st, &h) {
        return r;
    }
    if let Err(e) = st.db.set_setting("maintenance", if req.on { "1" } else { "0" }) {
        return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response();
    }
    let text = match req.text {
        Some(t) => {
            let t = t.trim().to_string();
            if let Err(e) = st.db.set_setting("maintenance_text", &t) {
                return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response();
            }
            t
        }
        None => st.db.get_setting("maintenance_text").ok().flatten().unwrap_or_default(),
    };
    Json(json!({ "ok": true, "maintenance": req.on, "maintenance_text": text })).into_response()
}

#[derive(Deserialize)]
pub(super) struct RegistrationReq {
    open: bool,
}

pub(super) async fn api_admin_registration_put(
    State(st): State<Arc<AppState>>,
    h: HeaderMap,
    ApiJson(req): ApiJson<RegistrationReq>,
) -> Response {
    if let Err(r) = require_admin(&st, &h) {
        return r;
    }
    let v = if req.open { "1" } else { "0" };
    match st.db.set_setting("registration_open", v) {
        Ok(_) => Json(json!({ "ok": true, "registration_open": req.open })).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct SplashReq {
    on: bool,
}

pub(super) async fn api_admin_splash_put(
    State(st): State<Arc<AppState>>,
    h: HeaderMap,
    ApiJson(req): ApiJson<SplashReq>,
) -> Response {
    if let Err(r) = require_admin(&st, &h) {
        return r;
    }
    let v = if req.on { "1" } else { "0" };
    match st.db.set_setting("splash", v) {
        Ok(_) => Json(json!({ "ok": true, "splash": req.on })).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct UserIdReq {
    id: i64,
}

pub(super) async fn api_admin_user_delete(
    State(st): State<Arc<AppState>>,
    h: HeaderMap,
    ApiJson(req): ApiJson<UserIdReq>,
) -> Response {
    let me = match require_admin(&st, &h) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if me.id == req.id {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "不能删除自己" }))).into_response();
    }
    let Some(target) = st.db.find_user_by_id(req.id).ok().flatten() else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "用户不存在" }))).into_response();
    };
    if target.role == "admin" {
        let admins = st.db.list_users().map(|us| us.into_iter().filter(|u| u.role == "admin").count()).unwrap_or(0);
        if admins <= 1 {
            return (StatusCode::BAD_REQUEST, Json(json!({ "error": "至少要保留一名管理员" }))).into_response();
        }
    }
    match st.db.delete_user(req.id) {
        Ok(_) => Json(json!({ "ok": true })).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct ScanQuery {
    /// Force scan: mark entries missing and clean caches even when no files were found (suspected mount loss).
    /// Accepts `1/true/yes/on` (commonly `?force=1` in URLs).
    force: Option<String>,
    /// Re-probe container and codec information for every indexed file (`?probe=1`).
    probe: Option<String>,
}

pub(super) async fn api_scan(
    State(st): State<Arc<AppState>>,
    h: HeaderMap,
    ApiQuery(q): ApiQuery<ScanQuery>,
) -> Response {
    if let Err(r) = require_admin(&st, &h) {
        return r;
    }
    let force = q
        .force
        .as_deref()
        .map(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
        .unwrap_or(false);
    let probe = q
        .probe
        .as_deref()
        .map(|v| matches!(v.to_ascii_lowercase().as_str(), "1" | "true" | "yes" | "on"))
        .unwrap_or(false);
    if probe && !st.scan.is_running() {
        if let Err(e) = st.db.reset_probes() {
            tracing::error!("重置编码探测失败: {e}");
        }
    }
    transcode::pause(&st);
    let started = st
        .scan
        .spawn_scan(Arc::clone(&st.config()), st.db.clone(), st.data_dir.clone(), force);
    if started {
        let st2 = Arc::clone(&st);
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
        transcode::resume(&st);
    }
    Json(json!({ "started": started })).into_response()
}

pub(super) async fn api_scan_status(State(st): State<Arc<AppState>>) -> Response {
    Json(st.scan.snapshot()).into_response()
}

pub(super) async fn api_admin_libraries(State(st): State<Arc<AppState>>, h: HeaderMap) -> Response {
    if let Err(r) = require_admin(&st, &h) {
        return r;
    }
    let cfg = st.config();
    let libs: Vec<_> = cfg
        .libraries
        .iter()
        .map(|l| {
            let last = st.db.last_scan(&l.id).ok().flatten();
            json!({
                "id": l.id,
                "name": l.name,
                "path": l.path,
                "allowed_users": l.allowed_users,
                "videos": st.db.media_count(&l.id).unwrap_or(0),
                "root_exists": StdPath::new(&l.path).exists(),
                "last_scan": last,
            })
        })
        .collect();
    Json(json!({ "libraries": libs })).into_response()
}

/// Writes the modified configuration back to config.toml and reloads it in memory.
pub(super) fn persist_config(st: &AppState, cfg: &Config) -> Result<(), String> {
    cfg.save(&st.cfg_path).map_err(|e| format!("写入配置失败: {e}"))?;
    let reloaded = Config::load(&st.cfg_path).map_err(|e| format!("重新加载配置失败: {e}"))?;
    *st.cfg.write().unwrap() = Arc::new(reloaded);
    Ok(())
}

pub(super) fn slugify_library_id(name: &str, existing: &[String]) -> String {
    let mut base: String = name
        .chars()
        .filter(|c| c.is_alphanumeric() || *c == '-' || *c == '_')
        .collect::<String>()
        .to_lowercase();
    if base.is_empty() { base = "lib".into(); }
    if base.chars().count() > 24 { base = base.chars().take(24).collect(); }
    let mut candidate = base.clone();
    let mut n = 2;
    while existing.iter().any(|x| x == &candidate) {
        candidate = format!("{base}-{n}");
        n += 1;
    }
    candidate
}

#[derive(Deserialize)]
pub(super) struct LibraryReq {
    name: String,
    path: String,
    #[serde(default)]
    allowed_users: Vec<String>,
}

pub(super) async fn api_admin_library_add(
    State(st): State<Arc<AppState>>,
    h: HeaderMap,
    ApiJson(req): ApiJson<LibraryReq>,
) -> Response {
    if let Err(r) = require_admin(&st, &h) {
        return r;
    }
    let name = req.name.trim().to_string();
    let path = req.path.trim().to_string();
    if name.is_empty() || name.chars().count() > 40 {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "名称不能为空且不超过 40 字" }))).into_response();
    }
    if path.is_empty() || !StdPath::new(&path).is_dir() {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "路径不存在或不是目录" }))).into_response();
    }
    let allowed: Vec<String> = req.allowed_users.iter().map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
    let mut cfg = (*st.config()).clone();
    let existing: Vec<String> = cfg.libraries.iter().map(|l| l.id.clone()).collect();
    if cfg.libraries.iter().any(|l| l.path == path) {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "该路径已在媒体库中" }))).into_response();
    }
    let id = slugify_library_id(&name, &existing);
    cfg.libraries.push(crate::config::Library { id: id.clone(), name: name.clone(), path, allowed_users: allowed });
    if let Err(e) = persist_config(&st, &cfg) {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e }))).into_response();
    }
    rescan_after_change(&st).await;
    Json(json!({ "ok": true, "id": id })).into_response()
}

pub(super) async fn api_admin_library_update(
    State(st): State<Arc<AppState>>,
    h: HeaderMap,
    AxPath(id): AxPath<String>,
    ApiJson(req): ApiJson<LibraryReq>,
) -> Response {
    if let Err(r) = require_admin(&st, &h) {
        return r;
    }
    let name = req.name.trim().to_string();
    let path = req.path.trim().to_string();
    if name.is_empty() || name.chars().count() > 40 {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "名称不能为空且不超过 40 字" }))).into_response();
    }
    if path.is_empty() || !StdPath::new(&path).is_dir() {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "路径不存在或不是目录" }))).into_response();
    }
    let allowed: Vec<String> = req.allowed_users.iter().map(|x| x.trim().to_string()).filter(|x| !x.is_empty()).collect();
    // Library changes suspend conversion and scanning, then re-index from scratch.
    stop_scan(&st.scan).await;
    let mut cfg = (*st.config()).clone();
    if !cfg.libraries.iter().any(|l| l.id == id) {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "媒体库不存在" }))).into_response();
    }
    if cfg.libraries.iter().any(|l| l.id != id && l.path == path) {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "该路径已在其他媒体库中" }))).into_response();
    }
    let lib = cfg.libraries.iter_mut().find(|l| l.id == id).unwrap();
    let path_changed = lib.path != path;
    lib.name = name;
    lib.path = path;
    lib.allowed_users = allowed;
    if let Err(e) = persist_config(&st, &cfg) {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e }))).into_response();
    }
    let _ = path_changed;
    rescan_after_change(&st).await;
    Json(json!({ "ok": true })).into_response()
}

pub(super) async fn api_admin_library_delete(
    State(st): State<Arc<AppState>>,
    h: HeaderMap,
    AxPath(id): AxPath<String>,
) -> Response {
    if let Err(r) = require_admin(&st, &h) {
        return r;
    }
    transcode::pause(&st);
    stop_scan(&st.scan).await;
    let mut cfg = (*st.config()).clone();
    let before = cfg.libraries.len();
    cfg.libraries.retain(|l| l.id != id);
    if cfg.libraries.len() == before {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "媒体库不存在" }))).into_response();
    }
    if let Err(e) = persist_config(&st, &cfg) {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e }))).into_response();
    }
    let ids = st.db.library_media_ids(&id).unwrap_or_default();
    let removed = st.db.delete_library_media(&id).unwrap_or(0);
    // Remove thumbnails, failure markers, and transcode cache for this library to avoid orphaned files.
    let data_dir = st.data_dir.clone();
    tokio::task::spawn_blocking(move || {
        let dir = data_dir.join("thumbs");
        let tdir = data_dir.join("transcode");
        for mid in ids {
            let p = dir.join(format!("{mid}.jpg"));
            let _ = std::fs::remove_file(&p);
            let _ = std::fs::remove_file(crate::thumbs::failed_marker(&p));
            let t = tdir.join(format!("{mid}.mp4"));
            let _ = std::fs::remove_file(&t);
            let _ = std::fs::remove_file(crate::transcode::failed_marker(&t));
        }
    })
    .await
    .ok();
    transcode::resume(&st);
    Json(json!({ "ok": true, "removed": removed })).into_response()
}

#[derive(Deserialize)]
pub(super) struct CreateUserReq {
    username: String,
    password: String,
    #[serde(default)]
    role: Option<String>,
}

pub(super) async fn api_admin_user_create(
    State(st): State<Arc<AppState>>,
    h: HeaderMap,
    ApiJson(req): ApiJson<CreateUserReq>,
) -> Response {
    if let Err(r) = require_admin(&st, &h) {
        return r;
    }
    let username = req.username.trim().to_string();
    if username.chars().count() < 2 || username.chars().count() > 24 {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "用户名长度需为 2-24 字" }))).into_response();
    }
    if req.password.chars().count() < 6 {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "密码至少 6 位" }))).into_response();
    }
    let role = match req.role.as_deref() {
        Some("admin") => "admin",
        Some("user") | None => "user",
        _ => return (StatusCode::BAD_REQUEST, Json(json!({ "error": "角色不合法" }))).into_response(),
    };
    if st.db.find_user_by_name(&username).ok().flatten().is_some() {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "用户名已存在" }))).into_response();
    }
    let hash = match auth::hash_password(&req.password) {
        Ok(h) => h,
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    };
    match st.db.create_user(&username, &hash, role) {
        Ok(id) => Json(json!({ "ok": true, "id": id })).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct PasswordReq {
    id: i64,
    password: String,
}

pub(super) async fn api_admin_user_password(
    State(st): State<Arc<AppState>>,
    h: HeaderMap,
    ApiJson(req): ApiJson<PasswordReq>,
) -> Response {
    let me = match require_admin(&st, &h) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if req.password.chars().count() < 6 {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "密码至少 6 位" }))).into_response();
    }
    if st.db.find_user_by_id(req.id).ok().flatten().is_none() {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "用户不存在" }))).into_response();
    }
    let hash = match auth::hash_password(&req.password) {
        Ok(h) => h,
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    };
    if let Err(e) = st.db.set_user_password(req.id, &hash) {
        return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response();
    }
    if req.id != me.id {
        let _ = st.db.delete_user_sessions(req.id);
    }
    Json(json!({ "ok": true })).into_response()
}

#[derive(Deserialize)]
pub(super) struct ServerReq {
    host: String,
    port: u16,
    #[serde(default)]
    trust_proxy: Option<bool>,
    #[serde(default)]
    extensions: Option<Vec<String>>,
    #[serde(default)]
    transcode: Option<bool>,
    #[serde(default)]
    transcode_height: Option<u32>,
    #[serde(default)]
    transcode_mode: Option<String>,
    #[serde(default)]
    transcode_start: Option<String>,
    #[serde(default)]
    transcode_end: Option<String>,
    #[serde(default)]
    transcode_overwrite: Option<bool>,
}

pub(super) async fn api_admin_server_put(
    State(st): State<Arc<AppState>>,
    h: HeaderMap,
    ApiJson(req): ApiJson<ServerReq>,
) -> Response {
    if let Err(r) = require_admin(&st, &h) {
        return r;
    }
    let host = req.host.trim().to_string();
    if host.is_empty() {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "主机不能为空" }))).into_response();
    }
    if req.port == 0 {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "端口不合法" }))).into_response();
    }
    let mut extensions = None;
    if let Some(list) = req.extensions {
        let mut out: Vec<String> = Vec::new();
        for raw in list {
            let ext = raw.trim().trim_start_matches('.').to_ascii_lowercase();
            if ext.is_empty() {
                continue;
            }
            if ext.len() > 10 || !ext.chars().all(|c| c.is_ascii_alphanumeric()) {
                return (StatusCode::BAD_REQUEST, Json(json!({ "error": "扩展名不合法（最多 50 个，每个不超过 10 个字符）" }))).into_response();
            }
            if !out.contains(&ext) {
                out.push(ext);
            }
            if out.len() > 50 {
                return (StatusCode::BAD_REQUEST, Json(json!({ "error": "扩展名不合法（最多 50 个，每个不超过 10 个字符）" }))).into_response();
            }
        }
        if out.is_empty() {
            return (StatusCode::BAD_REQUEST, Json(json!({ "error": "至少保留一个扩展名" }))).into_response();
        }
        extensions = Some(out);
    }
    if let Some(h) = req.transcode_height {
        if !(144..=2160).contains(&h) {
            return (StatusCode::BAD_REQUEST, Json(json!({ "error": "转码高度需在 144-2160 之间" }))).into_response();
        }
    }
    if let Some(mode) = &req.transcode_mode {
        if mode != "immediate" && mode != "idle" {
            return (StatusCode::BAD_REQUEST, Json(json!({ "error": "转码模式不合法" }))).into_response();
        }
    }
    for t in [&req.transcode_start, &req.transcode_end].into_iter().flatten() {
        if !crate::transcode::valid_hhmm(t) {
            return (StatusCode::BAD_REQUEST, Json(json!({ "error": "时间需为 HH:MM 格式" }))).into_response();
        }
    }
    let mut cfg = (*st.config()).clone();
    let restart_required = cfg.server.host != host || cfg.server.port != req.port;
    let mut reindex = false;
    cfg.server.host = host;
    cfg.server.port = req.port;
    if let Some(v) = req.trust_proxy {
        cfg.server.trust_proxy = v;
    }
    if let Some(v) = extensions {
        reindex = true;
        cfg.media.extensions = v;
    }
    if let Some(v) = req.transcode {
        reindex = true;
        cfg.media.transcode = v;
    }
    if let Some(v) = req.transcode_height {
        cfg.media.transcode_height = v;
    }
    if let Some(v) = req.transcode_mode {
        reindex = true;
        cfg.media.transcode_mode = v;
    }
    if let Some(v) = req.transcode_start {
        cfg.media.transcode_start = v;
    }
    if let Some(v) = req.transcode_end {
        cfg.media.transcode_end = v;
    }
    if let Some(v) = req.transcode_overwrite {
        reindex = true;
        cfg.media.transcode_overwrite = v;
    }
    if let Err(e) = persist_config(&st, &cfg) {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e }))).into_response();
    }
    if reindex {
        // Extension, transcode, or target changes move files between the ready and pending indexes.
        rescan_after_change(&st).await;
    }
    Json(json!({ "ok": true, "restart_required": restart_required })).into_response()
}

pub(super) async fn api_admin_restart(State(st): State<Arc<AppState>>, h: HeaderMap) -> Response {
    if let Err(r) = require_admin(&st, &h) {
        return r;
    }
    let exe = std::env::current_exe();
    let cfg = std::fs::canonicalize(&st.cfg_path).unwrap_or_else(|_| st.cfg_path.clone());
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(400));
        let exe = match exe {
            Ok(e) => e,
            Err(e) => {
                eprintln!("重启失败：{e}");
                std::process::exit(1);
            }
        };
        use std::os::unix::process::CommandExt;
        let err = std::process::Command::new(exe).arg(cfg).exec();
        eprintln!("重启失败：{err}");
        std::process::exit(1);
    });
    Json(json!({ "ok": true, "restarting": true })).into_response()
}

pub(super) async fn api_admin_shutdown(State(st): State<Arc<AppState>>, h: HeaderMap) -> Response {
    if let Err(r) = require_admin(&st, &h) {
        return r;
    }
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_millis(400));
        std::process::exit(0);
    });
    Json(json!({ "ok": true, "stopping": true })).into_response()
}

pub(super) async fn api_admin_users(State(st): State<Arc<AppState>>, h: HeaderMap) -> Response {
    if let Err(r) = require_admin(&st, &h) {
        return r;
    }
    match st.db.list_users() {
        Ok(users) => Json(json!({ "users": users })).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct RoleReq {
    id: i64,
    role: String,
}

pub(super) async fn api_admin_set_role(State(st): State<Arc<AppState>>, h: HeaderMap, ApiJson(req): ApiJson<RoleReq>) -> Response {
    let me = match require_admin(&st, &h) {
        Ok(u) => u,
        Err(r) => return r,
    };
    if req.role != "admin" && req.role != "user" {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "角色不合法" }))).into_response();
    }
    if me.id == req.id {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "不能修改自己的角色" }))).into_response();
    }
    if st.db.find_user_by_id(req.id).ok().flatten().is_none() {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "用户不存在" }))).into_response();
    }
    match st.db.set_user_role(req.id, &req.role) {
        Ok(_) => Json(json!({ "ok": true })).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct CustomButtonReq {
    enabled: bool,
    label: Option<String>,
    kind: Option<String>,
    payload: Option<String>,
    admin_only: Option<bool>,
}

pub(super) async fn api_admin_custom_button_put(
    State(st): State<Arc<AppState>>,
    h: HeaderMap,
    ApiJson(req): ApiJson<CustomButtonReq>,
) -> Response {
    if let Err(r) = require_admin(&st, &h) {
        return r;
    }
    let label: String = req.label.unwrap_or_default().trim().chars().take(40).collect();
    let kind = req.kind.unwrap_or_default();
    if !matches!(kind.as_str(), "link" | "markdown" | "console") {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "按钮类型不合法" }))).into_response();
    }
    let payload = req.payload.unwrap_or_default();
    if payload.len() > 50_000 {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "按钮内容过长（最大 50000 字）" }))).into_response();
    }
    if req.enabled && kind == "link" {
        let p = payload.trim();
        if !(p.starts_with("http://") || p.starts_with("https://") || p.starts_with('/')) {
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({ "error": "链接必须以 http://、https:// 或 / 开头" })),
            )
                .into_response();
        }
    }
    if req.enabled && label.is_empty() {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "请填写按钮名称" }))).into_response();
    }
    let admin_only = req.admin_only.unwrap_or(false);
    let pairs: [(&str, String); 5] = [
        ("custom_btn_enabled", if req.enabled { "1".into() } else { "0".into() }),
        ("custom_btn_label", label.clone()),
        ("custom_btn_kind", kind.clone()),
        ("custom_btn_payload", payload.clone()),
        ("custom_btn_admin_only", if admin_only { "1".into() } else { "0".into() }),
    ];
    for (k, v) in pairs {
        if let Err(e) = st.db.set_setting(k, &v) {
            return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response();
        }
    }
    Json(json!({ "ok": true, "custom_button": custom_button_json(&st) })).into_response()
}

pub(super) async fn api_admin_stats(State(st): State<Arc<AppState>>, h: HeaderMap) -> Response {
    if let Err(r) = require_admin(&st, &h) {
        return r;
    }
    let cfg = st.config();
    let libs: Vec<_> = cfg
        .libraries
        .iter()
        .map(|l| {
            json!({
                "id": l.id,
                "name": l.name,
                "videos": st.db.media_count(&l.id).unwrap_or(0),
                "last_scan": st.db.last_scan(&l.id).ok().flatten(),
            })
        })
        .collect();
    let video_total: i64 = cfg.libraries.iter().map(|l| st.db.media_count(&l.id).unwrap_or(0)).sum();
    let user_total = st.db.user_count().unwrap_or(0);
    let (transcode_pending, transcode_failed) = st.db.transcode_counts().unwrap_or((0, 0));
    Json(json!({
        "libraries": libs,
        "scan": st.scan.snapshot(),
        "version": env!("CARGO_PKG_VERSION"),
        "host": cfg.server.host,
        "port": cfg.server.port,
        "data_dir": cfg.server.data_dir,
        "config_path": st.cfg_path.to_string_lossy(),
        "video_total": video_total,
        "user_total": user_total,
        "transcode_pending": transcode_pending,
        "transcode_failed": transcode_failed,
        "online": online_count(&st),
    }))
        .into_response()
}

pub(super) async fn api_admin_thumbnails_status(
    State(st): State<Arc<AppState>>,
    h: HeaderMap,
) -> Response {
    if let Err(r) = require_admin(&st, &h) {
        return r;
    }
    let pending = match st.db.pending_thumb_count() {
        Ok(count) => count,
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": e.to_string() })),
            )
                .into_response();
        }
    };
    let active = match st.thumb_inflight.lock() {
        Ok(inflight) => inflight.len(),
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": format!("读取封面任务状态失败: {e}") })),
            )
                .into_response();
        }
    };
    Json(json!({ "pending": pending, "active": active })).into_response()
}

/// Clears failure marks on queued conversions so the worker picks them up again on its next pass.
pub(super) async fn api_admin_transcode_retry(State(st): State<Arc<AppState>>, h: HeaderMap) -> Response {
    if let Err(r) = require_admin(&st, &h) {
        return r;
    }
    match st.db.reset_transcode_failures() {
        Ok(n) => {
            let (pending, failed) = st.db.transcode_counts().unwrap_or((0, 0));
            Json(json!({ "ok": true, "retried": n, "pending": pending, "failed": failed })).into_response()
        }
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}
