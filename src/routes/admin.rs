use super::*;


pub(super) async fn api_admin_settings(State(st): State<Arc<AppState>>, AdminUser(_admin): AdminUser) -> Response {
    // One blocking hop for every setting + counters; nothing touches the database inline.
    let data = st
        .db_blocking(|db| {
            let get = |k: &str| db.get_setting(k).ok().flatten().unwrap_or_default();
            Ok((
                get("announcement"),
                get("maintenance") == "1",
                get("maintenance_text"),
                get("registration_open") != "0",
                get("splash") != "0",
                get("custom_btn_enabled") == "1",
                get("custom_btn_label"),
                get("custom_btn_kind"),
                get("custom_btn_payload"),
                get("custom_btn_admin_only") == "1",
                db.transcode_counts().unwrap_or((0, 0)),
            ))
        })
        .await
        .unwrap_or_default();
    let (announcement, maintenance, maintenance_text, registration_open, splash,
         cb_enabled, cb_label, cb_kind, cb_payload, cb_admin_only, (pending, failed)) = data;
    let cfg = st.config();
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
        "thumb_width": cfg.media.thumb_width,
        "thumb_workers": cfg.media.thumb_workers,
        "transcode_height": cfg.media.transcode_height,
        "transcode_overwrite": cfg.media.transcode_overwrite,
        "idle_scan_start": cfg.media.idle_scan_start,
        "idle_scan_end": cfg.media.idle_scan_end,
        "idle_scan_enabled": cfg.media.idle_scan_enabled,
        "log_file_enabled": cfg.logging.enabled,
        "log_file_dir": cfg.logging.dir,
        "log_file_max_mb": cfg.logging.max_file_bytes / (1024 * 1024),
        "log_file_max_files": cfg.logging.max_files,
        "log_file_dropped": st.file_log.dropped(),
        "log_limit": st.logs.lines.limit(),
        "activity_limit": st.activity.lines.limit(),
        "transcode_pending": pending,
        "transcode_failed": failed,
        "tagline": cfg.branding.tagline,
        "custom_button": {
            "enabled": cb_enabled,
            "label": cb_label,
            "kind": cb_kind,
            "payload": cb_payload,
            "admin_only": cb_admin_only,
        },
        "pipeline": st.pipeline.snapshot(),
    }))
    .into_response()
}

#[derive(Deserialize)]
pub(super) struct AnnouncementReq {
    text: Option<String>,
}

pub(super) async fn api_admin_announcement(
    State(st): State<Arc<AppState>>,
    AdminUser(_admin): AdminUser,
    ApiJson(req): ApiJson<AnnouncementReq>,
) -> Response {
    let text = req.text.unwrap_or_default();
    let t = text.clone();
    match st.db_blocking(move |db| db.set_setting("announcement", t.as_str())).await {
        Ok(_) => Json(json!({ "ok": true, "text": text })).into_response(),
        Err(e) => internal_error(e),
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
    AdminUser(_admin): AdminUser,
    ApiJson(req): ApiJson<MaintenanceReq>,
) -> Response {
    let on_val = if req.on { "1" } else { "0" };
    if let Err(e) = st.db_blocking(move |db| db.set_setting("maintenance", on_val)).await {
        return internal_error(e);
    }
    let text = match req.text {
        Some(t) => {
            let trimmed = t.trim().to_string();
            let store = trimmed.clone();
            if let Err(e) = st.db_blocking(move |db| db.set_setting("maintenance_text", store.as_str())).await {
                return internal_error(e);
            }
            trimmed
        }
        None => st.db_blocking(|db| Ok(db.get_setting("maintenance_text").ok().flatten().unwrap_or_default())).await.unwrap_or_default(),
    };
    Json(json!({ "ok": true, "maintenance": req.on, "maintenance_text": text })).into_response()
}

#[derive(Deserialize)]
pub(super) struct RegistrationReq {
    open: bool,
}

pub(super) async fn api_admin_registration_put(
    State(st): State<Arc<AppState>>,
    AdminUser(_admin): AdminUser,
    ApiJson(req): ApiJson<RegistrationReq>,
) -> Response {
    let v = if req.open { "1" } else { "0" };
    match st.db_blocking(move |db| db.set_setting("registration_open", v)).await {
        Ok(_) => Json(json!({ "ok": true, "registration_open": req.open })).into_response(),
        Err(e) => internal_error(e),
    }
}

#[derive(Deserialize)]
pub(super) struct SplashReq {
    on: bool,
}

pub(super) async fn api_admin_splash_put(
    State(st): State<Arc<AppState>>,
    AdminUser(_admin): AdminUser,
    ApiJson(req): ApiJson<SplashReq>,
) -> Response {
    let v = if req.on { "1" } else { "0" };
    match st.db_blocking(move |db| db.set_setting("splash", v)).await {
        Ok(_) => Json(json!({ "ok": true, "splash": req.on })).into_response(),
        Err(e) => internal_error(e),
    }
}

#[derive(Deserialize)]
pub(super) struct UserIdReq {
    id: i64,
}

pub(super) async fn api_admin_user_delete(
    State(st): State<Arc<AppState>>,
    AdminUser(admin): AdminUser,
    ApiJson(req): ApiJson<UserIdReq>,
) -> Response {
    let me = admin.clone();
    if me.id == req.id {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "不能删除自己" }))).into_response();
    }
    let del_id = req.id;
    let outcome = st
        .db_blocking(move |db| {
            let Some(target) = db.find_user_by_id(del_id).ok().flatten() else {
                return Ok(Err("用户不存在"));
            };
            if target.role == "admin" {
                let admins = db.list_users().map(|us| us.into_iter().filter(|u| u.role == "admin").count()).unwrap_or(0);
                if admins <= 1 {
                    return Ok(Err("至少要保留一名管理员"));
                }
            }
            db.delete_user(del_id)?;
            Ok(Ok(()))
        })
        .await;
    match outcome {
        Ok(Ok(())) => Json(json!({ "ok": true })).into_response(),
        Ok(Err(msg)) => {
            let code = if msg == "用户不存在" { StatusCode::NOT_FOUND } else { StatusCode::BAD_REQUEST };
            (code, Json(json!({ "error": msg }))).into_response()
        }
        Err(e) => internal_error(e),
    }
}

/// Manual trigger: the single "扫描媒体库" button starts the whole pipeline
/// (scan -> probe -> transcode if needed -> cover -> publish).
pub(super) async fn api_admin_scan(State(st): State<Arc<AppState>>, AdminUser(admin): AdminUser) -> Response {
    let started = crate::pipeline::spawn(Arc::clone(&st), false);
    if started {
        admin_activity_k(&st, admin.username.as_str(), "act.scan.trigger", Vec::new(), "手动触发「扫描媒体库」").await;
    } else {
        st.activity.warn_k(
            admin.username.as_str(),
            "act.scan.dup",
            Vec::new(),
            "重复点击「扫描媒体库」：已在运行中",
        );
    }
    Json(json!({ "started": started, "running": st.pipeline.is_running() })).into_response()
}

/// Progress snapshot for the admin page (polled while scanning).
pub(super) async fn api_admin_scan_status(State(st): State<Arc<AppState>>, AdminUser(_admin): AdminUser) -> Response {
    let (pending, failed, published) = st
        .db_blocking(|db| {
            let tc = db.transcode_counts()?;
            Ok((tc.0, tc.1, db.media_count_all()?))
        })
        .await
        .unwrap_or((0, 0, 0));
    let (logs, summary) = st.logs.filtered(None);
    Json(json!({
        "pipeline": st.pipeline.snapshot(),
        "transcode_pending": pending,
        "transcode_failed": failed,
        "published": published,
        "logs": logs,
        "log_summary": summary,
        "log_limit": st.logs.lines.limit(),
        "activity_limit": st.activity.lines.limit(),
    }))
    .into_response()
}

pub(super) async fn api_admin_libraries(State(st): State<Arc<AppState>>, AdminUser(_admin): AdminUser) -> Response {
    let cfg = st.config();
    let ids: Vec<String> = cfg.libraries.iter().map(|l| l.id.clone()).collect();
    let stats = st.db_blocking(move |db| {
        ids.iter()
            .map(|id| Ok((db.media_count(id)?, db.last_scan(id)?)))
            .collect::<anyhow::Result<Vec<_>>>()
    }).await.unwrap_or_default();
    let libs: Vec<_> = cfg
        .libraries
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let (videos, last) = stats.get(i).cloned().unwrap_or((0, None));
            json!({
                "id": l.id,
                "name": l.name,
                "path": l.path,
                "allowed_users": l.allowed_users,
                "videos": videos,
                "root_exists": StdPath::new(&l.path).exists(),
                "last_scan": last,
            })
        })
        .collect();
    Json(json!({ "libraries": libs })).into_response()
}

/// Writes the modified configuration back to config.toml and reloads it in memory.
pub(super) fn persist_config(st: &AppState, cfg: &Config) -> Result<(), String> {
    cfg.validate().map_err(|m| format!("配置校验失败: {m}"))?;
    cfg.save(&st.cfg_path).map_err(|e| format!("写入配置失败: {e}"))?;
    let reloaded = Config::load(&st.cfg_path).map_err(|e| format!("重新加载配置失败: {e}"))?;
    *st.cfg.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(reloaded);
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

/// Validation failures are the admin's to fix (400); everything else is a server fault.
pub(super) fn config_fail(e: String) -> Response {
    match e.strip_prefix("配置校验失败: ") {
        Some(msg) => (StatusCode::BAD_REQUEST, Json(json!({ "error": msg }))).into_response(),
        None => internal_error(e),
    }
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
    AdminUser(admin): AdminUser,
    ApiJson(req): ApiJson<LibraryReq>,
) -> Response {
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
        return config_fail(e);
    }
    admin_activity_k(&st, admin.username.as_str(), "act.lib.add", vec![name.clone()], format!("添加媒体库「{}」", name)).await;
    Json(json!({ "ok": true, "id": id })).into_response()
}

pub(super) async fn api_admin_library_update(
    State(st): State<Arc<AppState>>,
    AdminUser(admin): AdminUser,
    AxPath(id): AxPath<String>,
    ApiJson(req): ApiJson<LibraryReq>,
) -> Response {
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
    // Validate first: a bogus request must not kill a running scan. Only a request that will
    // actually modify the library stops the pipeline.
    if !cfg.libraries.iter().any(|l| l.id == id) {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "媒体库不存在" }))).into_response();
    }
    if cfg.libraries.iter().any(|l| l.id != id && l.path == path) {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "该路径已在其他媒体库中" }))).into_response();
    }
    // Library changes stop the running pipeline, then re-run it from scratch.
    stop_pipeline(&st).await;
    let lib = cfg.libraries.iter_mut().find(|l| l.id == id).unwrap();
    let path_changed = lib.path != path;
    let old_path = lib.path.clone();
    lib.name = name;
    lib.path = path;
    lib.allowed_users = allowed;
    if let Err(e) = persist_config(&st, &cfg) {
        return config_fail(e);
    }
    if path_changed {
        // Every row still points at the OLD root; leaving them behind would show dead entries in
        // the feed (open -> 404) until the next scan happened to mark them missing. Drop the index
        // and generated files now; the new root is re-indexed on the next scan.
        let lib_id = id.clone();
        let (rows, deleted) = st
            .db_blocking(move |db| {
                let rows = db.library_media_paths(&lib_id)?;
                let n = db.delete_library_media(&lib_id)?;
                Ok((rows, Some(n)))
            })
            .await
            .unwrap_or_else(|e| {
                tracing::error!("清理媒体库 {id} 的旧索引失败: {e}");
                (Vec::new(), None)
            });
        if deleted.is_none() {
            return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": "路径已更新，但旧索引清理失败，请重新扫描" }))).into_response();
        }
        let data_dir = st.data_dir.clone();
        tokio::task::spawn_blocking(move || cleanup_media_files(&data_dir, &old_path, &rows)).await.ok();
    }
    admin_activity_k(&st, admin.username.as_str(), "act.lib.update", vec![id.clone()], format!("更新媒体库「{}」", id)).await;
    Json(json!({ "ok": true })).into_response()
}

pub(super) async fn api_admin_library_delete(
    State(st): State<Arc<AppState>>,
    AdminUser(admin): AdminUser,
    AxPath(id): AxPath<String>,
) -> Response {
    let mut cfg = (*st.config()).clone();
    // Validate first: a bogus id must not kill a running scan.
    let Some(root) = cfg.libraries.iter().find(|l| l.id == id).map(|l| l.path.clone()) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "媒体库不存在" }))).into_response();
    };
    stop_pipeline(&st).await;
    let lib_id = id.clone();
    let rows = st.db_blocking(move |db| db.library_media_paths(&lib_id)).await.unwrap_or_default();
    let before = cfg.libraries.len();
    cfg.libraries.retain(|l| l.id != id);
    if cfg.libraries.len() == before {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "媒体库不存在" }))).into_response();
    }
    if let Err(e) = persist_config(&st, &cfg) {
        return config_fail(e);
    }
    let lib_id = id.clone();
    let removed = match st.db_blocking(move |db| db.delete_library_media(&lib_id)).await {
        Ok(n) => n,
        Err(e) => {
            tracing::error!("删除媒体库 {id} 的索引失败: {e}");
            return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({ "error": "媒体库已从配置移除，但索引清理失败，请重试" }))).into_response();
        }
    };
    // Remove covers, failure markers and transcoded copies for this library so no orphaned files
    // are left behind (the previous code looked in a `data/transcode/` directory that is not used).
    let data_dir = st.data_dir.clone();
    tokio::task::spawn_blocking(move || cleanup_media_files(&data_dir, &root, &rows)).await.ok();
    admin_activity_k(&st, admin.username.as_str(), "act.lib.delete", vec![id.clone()], format!("删除媒体库「{}」", id)).await;
    Json(json!({ "ok": true, "removed": removed })).into_response()
}

/// Deletes generated artifacts for media rows: cover thumbnail, failure markers, and — when the
/// entry is a transcoded copy — the converted file and its failed marker.
fn cleanup_media_files(data_dir: &StdPath, root: &str, rows: &[(i64, String, String)]) {
    let thumbs = data_dir.join("thumbs");
    for (id, folder, rel) in rows {
        let p = thumbs.join(format!("{id}.jpg"));
        let _ = std::fs::remove_file(&p);
        let _ = std::fs::remove_file(crate::thumbs::failed_marker(&p));
        let name = rel.rsplit('/').next().unwrap_or(rel);
        if name.contains(".transcoded") {
            let src = StdPath::new(root).join(folder).join(name);
            let _ = std::fs::remove_file(&src);
            let _ = std::fs::remove_file(crate::transcode::failed_marker(&src));
        }
    }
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
    AdminUser(admin): AdminUser,
    ApiJson(req): ApiJson<CreateUserReq>,
) -> Response {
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
    // Argon2 hashing + existence check in one blocking hop.
    let pw = req.password;
    let name = username.clone();
    let role_c = role.to_string();
    let outcome = st
        .db_blocking(move |db| {
            if db.find_user_by_name(&name).ok().flatten().is_some() {
                return Ok(Err("用户名已存在"));
            }
            let hash = auth::hash_password(&pw).map_err(|e| anyhow::anyhow!("{e}"))?;
            let id = db.create_user(&name, &hash, &role_c)?;
            Ok(Ok(id))
        })
        .await;
    match outcome {
        Ok(Ok(id)) => {
            admin_activity_k(&st, admin.username.as_str(), "act.user.create", vec![username.clone()], format!("创建成员「{}」", username)).await;
            Json(json!({ "ok": true, "id": id })).into_response()
        }
        Ok(Err("用户名已存在")) => {
            (StatusCode::BAD_REQUEST, Json(json!({ "error": "用户名已存在" }))).into_response()
        }
        Ok(Err(msg)) => internal_error(msg),
        Err(e) => internal_error(e),
    }
}

#[derive(Deserialize)]
pub(super) struct PasswordReq {
    id: i64,
    password: String,
}

pub(super) async fn api_admin_user_password(
    State(st): State<Arc<AppState>>,
    AdminUser(admin): AdminUser,
    ApiJson(req): ApiJson<PasswordReq>,
) -> Response {
    let me = admin.clone();
    if req.password.chars().count() < 6 {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "密码至少 6 位" }))).into_response();
    }
    let reset_id = req.id;
    let keep_current = req.id == me.id;
    let pw = req.password;
    let outcome = st
        .db_blocking(move |db| {
            if db.find_user_by_id(reset_id).ok().flatten().is_none() {
                return Ok(Err("用户不存在"));
            }
            let hash = auth::hash_password(&pw).map_err(|e| anyhow::anyhow!("{e}"))?;
            db.set_user_password(reset_id, &hash)?;
            if !keep_current {
                let _ = db.delete_user_sessions(reset_id);
            }
            Ok(Ok(()))
        })
        .await;
    match outcome {
        Ok(Ok(())) => {}
        Ok(Err("用户不存在")) => {
            return (StatusCode::NOT_FOUND, Json(json!({ "error": "用户不存在" }))).into_response();
        }
        Ok(Err(msg)) => return internal_error(msg),
        Err(e) => return internal_error(e),
    }
    admin_activity_k(&st, admin.username.as_str(), "act.user.reset", vec![req.id.to_string()], format!("重置成员密码（用户 {}）", req.id)).await;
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
    thumb_width: Option<u32>,
    #[serde(default)]
    thumb_workers: Option<u32>,
    #[serde(default)]
    transcode_height: Option<u32>,
    #[serde(default)]
    transcode_overwrite: Option<bool>,
    #[serde(default)]
    idle_scan_start: Option<String>,
    #[serde(default)]
    idle_scan_end: Option<String>,
    #[serde(default)]
    idle_scan_enabled: Option<bool>,
}

pub(super) async fn api_admin_server_put(
    State(st): State<Arc<AppState>>,
    AdminUser(admin): AdminUser,
    ApiJson(req): ApiJson<ServerReq>,
) -> Response {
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
    if let Some(w) = req.thumb_width {
        if !(120..=1920).contains(&w) {
            return (StatusCode::BAD_REQUEST, Json(json!({ "error": "缩略图宽度需在 120-1920 之间" }))).into_response();
        }
    }
    if let Some(wk) = req.thumb_workers {
        if !(1..=8).contains(&wk) {
            return (StatusCode::BAD_REQUEST, Json(json!({ "error": "缩略图并发数需在 1-8 之间" }))).into_response();
        }
    }
    if let Some(hgt) = req.transcode_height {
        if !(144..=2160).contains(&hgt) {
            return (StatusCode::BAD_REQUEST, Json(json!({ "error": "转码高度需在 144-2160 之间" }))).into_response();
        }
    }
    if let Some(sv) = req.idle_scan_start.as_ref() {
        if !crate::transcode::valid_hhmm(sv) {
            return (StatusCode::BAD_REQUEST, Json(json!({ "error": "时间需为 HH:MM 格式" }))).into_response();
        }
    }
    if let Some(ev) = req.idle_scan_end.as_ref() {
        if !crate::transcode::valid_hhmm(ev) {
            return (StatusCode::BAD_REQUEST, Json(json!({ "error": "时间需为 HH:MM 格式" }))).into_response();
        }
    }
    let mut cfg = (*st.config()).clone();
    let restart_required = cfg.server.host != host || cfg.server.port != req.port;
    cfg.server.host = host;
    cfg.server.port = req.port;
    if let Some(v) = req.trust_proxy {
        cfg.server.trust_proxy = v;
    }
    if let Some(v) = extensions {
        cfg.media.extensions = v;
    }
    if let Some(v) = req.thumb_width {
        cfg.media.thumb_width = v;
    }
    if let Some(v) = req.thumb_workers {
        cfg.media.thumb_workers = v as usize;
    }
    if let Some(v) = req.transcode_height {
        cfg.media.transcode_height = v;
    }
    if let Some(v) = req.transcode_overwrite {
        cfg.media.transcode_overwrite = v;
    }
    if let Some(v) = req.idle_scan_start {
        cfg.media.idle_scan_start = v;
    }
    if let Some(v) = req.idle_scan_end {
        cfg.media.idle_scan_end = v;
    }
    if let Some(v) = req.idle_scan_enabled {
        cfg.media.idle_scan_enabled = v;
    }
    if let Err(e) = persist_config(&st, &cfg) {
        return config_fail(e);
    }
    admin_activity_k(&st, admin.username.as_str(), "act.settings.save", Vec::new(), "修改服务器/媒体设置").await;
    Json(json!({ "ok": true, "restart_required": restart_required })).into_response()
}

#[derive(Deserialize)]
pub(super) struct LoggingReq {
    enabled: bool,
    #[serde(default)]
    dir: Option<String>,
    #[serde(default)]
    max_file_bytes: Option<u64>,
    #[serde(default)]
    max_files: Option<usize>,
}

/// Enables/disables writing logs to disk and updates rotation limits. Effective immediately.
pub(super) async fn api_admin_logging_put(
    State(st): State<Arc<AppState>>,
    AdminUser(admin): AdminUser,
    ApiJson(req): ApiJson<LoggingReq>,
) -> Response {
    let mut cfg = (*st.config()).clone();
    cfg.logging.enabled = req.enabled;
    if let Some(d) = req.dir {
        cfg.logging.dir = d.trim().to_string();
    }
    if let Some(b) = req.max_file_bytes {
        cfg.logging.max_file_bytes = b;
    }
    if let Some(n) = req.max_files {
        cfg.logging.max_files = n;
    }
    if let Err(e) = persist_config(&st, &cfg) {
        return config_fail(e);
    }
    let opts = st.config().logging.file_options();
    st.file_log.reconfigure(opts);
    admin_activity_k(
        &st,
        admin.username.as_str(),
        if req.enabled { "act.logging.enable" } else { "act.logging.disable" },
        Vec::new(),
        if req.enabled { "开启日志落盘" } else { "关闭日志落盘" },
    )
    .await;
    Json(json!({ "ok": true, "log_file_enabled": cfg.logging.enabled })).into_response()
}

pub(super) async fn api_admin_restart(State(st): State<Arc<AppState>>, AdminUser(admin): AdminUser) -> Response {
    admin_activity_k(&st, admin.username.as_str(), "act.server.restart", Vec::new(), "重启服务").await;
    // Stop the pipeline first, exactly like the graceful-shutdown path: the running ffmpeg
    // must not survive into the replacement process and race a fresh scan into writing a
    // duplicate .transcoded-<id>.mp4. The WAL is flushed by the new process at startup if the
    // exec happens while a stream is still open; checkpointing here would risk a long stall.
    super::stop_pipeline_for_shutdown(&st).await;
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

pub(super) async fn api_admin_shutdown(State(st): State<Arc<AppState>>, AdminUser(admin): AdminUser) -> Response {
    admin_activity_k(&st, admin.username.as_str(), "act.server.stop", Vec::new(), "关闭服务").await;
    // SIGTERM so the graceful-shutdown path runs (WAL checkpoint, pipeline stop)
    // rather than signalling a group and killing ffmpeg children abruptly.
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_millis(400));
        let pid = std::process::id();
        let _ = std::process::Command::new("kill").arg("-TERM").arg(pid.to_string()).spawn();
    });
    Json(json!({ "ok": true, "stopping": true })).into_response()
}

pub(super) async fn api_admin_users(State(st): State<Arc<AppState>>, AdminUser(_admin): AdminUser) -> Response {
    match st.db_blocking(|db| db.list_users()).await {
        Ok(users) => Json(json!({ "users": users })).into_response(),
        Err(e) => internal_error(e),
    }
}

#[derive(Deserialize)]
pub(super) struct RoleReq {
    id: i64,
    role: String,
}

pub(super) async fn api_admin_set_role(State(st): State<Arc<AppState>>, AdminUser(admin): AdminUser, ApiJson(req): ApiJson<RoleReq>) -> Response {
    let me = admin.clone();
    if req.role != "admin" && req.role != "user" {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "角色不合法" }))).into_response();
    }
    if me.id == req.id {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "不能修改自己的角色" }))).into_response();
    }
    let role_id = req.id;
    let role_to = req.role.clone();
    match st
        .db_blocking(move |db| {
            let Some(target) = db.find_user_by_id(role_id).ok().flatten() else {
                return Ok(Err("用户不存在"));
            };
            if target.role == "admin" && role_to != "admin" {
                let admins = db.list_users().map(|us| us.into_iter().filter(|u| u.role == "admin").count()).unwrap_or(0);
                if admins <= 1 {
                    return Ok(Err("至少要保留一名管理员"));
                }
            }
            db.set_user_role(role_id, &role_to)?;
            Ok(Ok(()))
        })
        .await
    {
        Ok(Ok(())) => {
            admin_activity_k(&st, admin.username.as_str(), "act.user.role", vec![req.id.to_string(), req.role.clone()], format!("修改成员角色（用户 {} → {}）", req.id, req.role)).await;
            Json(json!({ "ok": true })).into_response()
        }
        Ok(Err("用户不存在")) => {
            (StatusCode::NOT_FOUND, Json(json!({ "error": "用户不存在" }))).into_response()
        }
        Ok(Err(msg)) => (StatusCode::BAD_REQUEST, Json(json!({ "error": msg }))).into_response(),
        Err(e) => internal_error(e),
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
    AdminUser(_admin): AdminUser,
    ApiJson(req): ApiJson<CustomButtonReq>,
) -> Response {
    let label: String = req.label.unwrap_or_default().trim().chars().take(40).collect();
    let kind = req.kind.unwrap_or_default();
    if !matches!(kind.as_str(), "link" | "markdown") {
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
    if let Err(e) = st.db_blocking(move |db| {
        for (k, v) in &pairs {
            db.set_setting(k, v.as_str())?;
        }
        Ok(())
    }).await {
        return internal_error(e);
    }
    // Admin-only handler: the caller just set these values, echo them without another read.
    Json(json!({ "ok": true, "custom_button": {
        "enabled": req.enabled,
        "label": label,
        "kind": kind,
        "payload": payload,
        "admin_only": admin_only,
    } })).into_response()
}

/// GET /api/admin/problems?kind=probe&limit=50&offset=0 — files needing manual attention.
pub(super) async fn api_admin_problems(State(st): State<Arc<AppState>>, AdminUser(_admin): AdminUser, ApiQuery(q): ApiQuery<ProblemsQuery>) -> Response {
    let kind = q.kind.clone().unwrap_or_else(|| "probe".into());
    let limit = q.limit.unwrap_or(50).clamp(1, 500);
    let offset = q.offset.unwrap_or(0).max(0);
    let k = kind.clone();
    let (counts, items) = match st.db_blocking(move |db| {
        let counts = db.problem_counts()?;
        let rows = db.problem_rows(&k, limit, offset)?;
        Ok((counts, rows))
    }).await {
        Ok(v) => v,
        Err(e) => return internal_error(e),
    };
    let cfg = st.config();
    let rows: Vec<_> = items
        .into_iter()
        .map(|(id, library_id, folder, file_name, mtime)| {
            let lib_name = cfg
                .libraries
                .iter()
                .find(|l| l.id == library_id)
                .map(|l| l.name.clone())
                .unwrap_or_else(|| library_id.clone());
            json!({
                "id": id,
                "library": lib_name,
                "folder": folder,
                "name": file_name,
                "reason": match kind.as_str() {
                    "missing" => "文件不存在",
                    "transcode" => "转码失败",
                    "pending" => "等待处理",
                    _ => "无法读取编码",
                },
                "mtime": mtime,
            })
        })
        .collect();
    Json(json!({
        "kind": kind,
        "counts": {
            "probe": counts.0,
            "transcode": counts.1,
            "missing": counts.2,
            "pending": counts.3,
        },
        "items": rows,
    }))
    .into_response()
}

#[derive(Deserialize)]
pub(super) struct ProblemsQuery {
    kind: Option<String>,
    limit: Option<i64>,
    offset: Option<i64>,
}

pub(super) async fn api_admin_stats(State(st): State<Arc<AppState>>, AdminUser(_admin): AdminUser) -> Response {
    let cfg = st.config();
    let ids: Vec<String> = cfg.libraries.iter().map(|l| l.id.clone()).collect();
    let (stats, user_total, transcode_pending, transcode_failed, pending_pipeline) = st
        .db_blocking(move |db| {
            let mut stats = Vec::new();
            for id in &ids {
                stats.push((db.media_count(id)?, db.last_scan(id)?));
            }
            let tc = db.transcode_counts()?;
            Ok((stats, db.user_count()?, tc.0, tc.1, db.pending_pipeline_count()?))
        })
        .await
        .unwrap_or_default();
    let libs: Vec<_> = cfg
        .libraries
        .iter()
        .enumerate()
        .map(|(i, l)| {
            let (videos, last) = stats.get(i).cloned().unwrap_or((0, None));
            json!({
                "id": l.id,
                "name": l.name,
                "videos": videos,
                "last_scan": last,
            })
        })
        .collect();
    let video_total: i64 = stats.iter().map(|(c, _)| *c).sum();
    Json(json!({
        "libraries": libs,
        "pipeline": st.pipeline.snapshot(),
        "version": env!("CARGO_PKG_VERSION"),
        "host": cfg.server.host,
        "port": cfg.server.port,
        "data_dir": cfg.server.data_dir,
        "config_path": st.cfg_path.to_string_lossy(),
        "video_total": video_total,
        "user_total": user_total,
        "transcode_pending": transcode_pending,
        "transcode_failed": transcode_failed,
        "pending_pipeline": pending_pipeline,
        "online": online_count(&st),
    }))
        .into_response()
}

pub(super) async fn api_admin_thumbnails_status(
    State(st): State<Arc<AppState>>,
    AdminUser(_admin): AdminUser,
) -> Response {
    let cover_candidates = st.db_blocking(|db| db.cover_candidate_count()).await.unwrap_or(0);
    let active = match st.thumb_inflight.lock() {
        Ok(inflight) => inflight.len(),
        Err(e) => {
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({ "error": format!("读取封面状态失败: {e}") })),
            )
                .into_response();
        }
    };
    Json(json!({ "pending": cover_candidates, "active": active })).into_response()
}

#[derive(Deserialize)]
pub(super) struct LogQuery {
    level: Option<String>,
}

fn log_level_param(q: &LogQuery) -> Option<&str> {
    q.level.as_deref().filter(|v| *v == "info" || *v == "warn" || *v == "error")
}

/// In-memory pipeline log (ring buffer, default 500 records, oldest dropped first).
pub(super) async fn api_admin_logs(
    State(st): State<Arc<AppState>>,
    AdminUser(_admin): AdminUser,
    ApiQuery(q): ApiQuery<LogQuery>,
) -> Response {
    let (logs, summary) = st.logs.filtered(log_level_param(&q));
    Json(json!({
        "logs": logs,
        "summary": summary,
        "limit": st.logs.lines.limit(),
    }))
    .into_response()
}

pub(super) async fn api_admin_logs_clear(State(st): State<Arc<AppState>>, AdminUser(_admin): AdminUser) -> Response {
    st.logs.lines.clear();
    *st.logs.summary.lock().unwrap_or_else(|e| e.into_inner()) = crate::logs::PipelineLogSummary::default();
    // Also drop the on-disk copies so a restart cannot resurrect cleared records. Only the
    // task-log files are removed; the activity feed has its own clear endpoint.
    st.file_log.truncate_files("pipeline");
    Json(json!({ "ok": true, "remaining": st.logs.lines.len() })).into_response()
}

/// In-memory activity feed (logins, playback, favorites, admin operations; default 500 records).
pub(super) async fn api_admin_activity(
    State(st): State<Arc<AppState>>,
    AdminUser(_admin): AdminUser,
    ApiQuery(q): ApiQuery<LogQuery>,
) -> Response {
    let entries = st.activity.filtered(log_level_param(&q));
    Json(json!({
        "activity": entries,
        "limit": st.activity.lines.limit(),
    }))
    .into_response()
}

pub(super) async fn api_admin_activity_clear(State(st): State<Arc<AppState>>, AdminUser(_admin): AdminUser) -> Response {
    st.activity.lines.clear();
    st.file_log.truncate_files("activity");
    Json(json!({ "ok": true })).into_response()
}

#[derive(Deserialize)]
pub(super) struct LogLimitReq {
    /// New ring buffer size (1-5000).
    limit: usize,
    /// "logs" (default) sets the media-library task log; "activity" sets the activity feed.
    #[serde(default)]
    target: Option<String>,
}

pub(super) async fn api_admin_log_limit(
    State(st): State<Arc<AppState>>,
    AdminUser(_admin): AdminUser,
    ApiJson(req): ApiJson<LogLimitReq>,
) -> Response {
    if !(1..=5000).contains(&req.limit) {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "日志条数需在 1-5000 之间" }))).into_response();
    }
    match req.target.as_deref() {
        Some("activity") => st.activity.lines.set_limit(req.limit),
        _ => st.logs.lines.set_limit(req.limit),
    }
    Json(json!({ "ok": true, "limit": req.limit, "log_limit": st.logs.lines.limit(), "activity_limit": st.activity.lines.limit() })).into_response()
}

/// Same as [`admin_activity`], but carries an i18n key so the client can render it in English.
/// Records an admin activity entry for the middleware-verified administrator. No database
/// access: the username comes from the `AdminUser` extractor at the call site.
pub(super) async fn admin_activity_k(st: &AppState, who: &str, key: &str, args: Vec<String>, msg: impl Into<String>) {
    st.activity.info_k(who, key, args, msg);
}
