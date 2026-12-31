use super::*;


#[derive(Serialize)]
pub(super) struct MeResp {
    user: Option<UserDto>,
    brand: serde_json::Value,
    libraries: Vec<LibDto>,
    admin: bool,
    stats: StatsDto,
    maintenance: bool,
    maintenance_text: String,
    registration_open: bool,
    splash: bool,
    announcement: String,
    custom_button: serde_json::Value,
    #[serde(skip_serializing_if = "Option::is_none")]
    prefs: Option<serde_json::Value>,
}

#[derive(Serialize, Clone, Default)]
pub(super) struct StatsDto {
    likes: i64,
    history: i64,
}

#[derive(Serialize, Clone)]
pub(super) struct UserDto {
    id: i64,
    username: String,
    role: String,
}

#[derive(Serialize, Clone)]
pub(super) struct LibDto {
    id: String,
    name: String,
    videos: i64,
    last_scan: Option<String>,
}

impl From<&User> for UserDto {
    fn from(u: &User) -> Self {
        UserDto { id: u.id, username: u.username.clone(), role: u.role.clone() }
    }
}

pub(super) fn online_count(st: &AppState) -> usize {
    presence::online_count(st)
}

/// Presence heartbeat from every open page, signed in or anonymous. The browser sends a stable
/// random `sid` (Kokona-Radio style) so visitors behind the same IP still count separately; the
/// client address is used as a fallback when no sid is present. Returns the online count and, when
/// the automatic pipeline is running, a message for the "automation in progress" notice.
pub(super) async fn api_presence(
    State(st): State<Arc<AppState>>,
    h: HeaderMap,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    ApiJson(req): ApiJson<presence::PresenceReq>,
) -> Response {
    let ip = client_ip(&st, &h, addr);
    let online = presence::touch(&st, req.sid.as_deref(), &ip);
    let busy = pipeline::busy_message(&st);
    Json(json!({ "ok": true, "online": online, "automation": busy })).into_response()
}

/// Public pipeline status used by the client to show the "automation in progress" notice.
/// The response is anonymous-safe: phase and counters only. `message` (and its key/args) can
/// contain restricted library names and file paths, so they are only returned to signed-in
/// users; anonymous callers also see this endpoint during maintenance, where those details
/// must not leak.
pub(super) async fn api_pipeline(State(st): State<Arc<AppState>>, h: HeaderMap) -> Response {
    let p = st.pipeline.snapshot();
    let signed_in = current_user(&st, &h).await.is_some();
    if !signed_in {
        return Json(json!({
            "running": p.running,
            "auto": p.auto,
            "phase": p.phase,
            "pending_left": p.pending_left,
        }))
        .into_response();
    }
    Json(json!({
        "running": p.running,
        "auto": p.auto,
        "phase": p.phase,
        "message": p.message,
        "message_key": p.message_key,
        "message_args": p.message_args,
        "pending_left": p.pending_left,
    }))
    .into_response()
}

/// Everything /api/me needs, fetched with ONE blocking hop instead of ~10 serial acquires from
/// the async worker. Library visibility is resolved by the caller from config; this closure only
/// aggregates the DB facts.
pub(super) async fn api_me(State(st): State<Arc<AppState>>, h: HeaderMap) -> Response {
    let user = current_user(&st, &h).await;
    let admin = user.as_ref().map(auth::is_admin).unwrap_or(false);
    let visible = st.visible_libraries(user.as_ref());
    let uid = user.as_ref().map(|u| u.id);
    let lib_ids: Vec<String> = visible.iter().map(|l| l.id.clone()).collect();
    let visible_ids: Vec<String> = lib_ids.clone();
    let data = st
        .db_blocking(move |db| {
            let mut settings: std::collections::HashMap<String, Option<String>> = std::collections::HashMap::new();
            for k in [
                "maintenance",
                "announcement",
                "maintenance_text",
                "registration_open",
                "splash",
                "brand_name",
                "brand_version",
                "custom_btn_enabled",
                "custom_btn_label",
                "custom_btn_kind",
                "custom_btn_payload",
                "custom_btn_admin_only",
            ] {
                if let Ok(v) = db.get_setting(k) {
                    settings.insert(k.to_string(), v);
                }
            }
            let maint_on = settings.get("maintenance").and_then(|v| v.as_deref()) == Some("1");
            let blocked = maint_on && !admin;
            // Library stats: published count + last scan per library.
            let mut lib_stats = Vec::new();
            if !blocked {
                for id in &visible_ids {
                    lib_stats.push((
                        id.clone(),
                        db.media_count(id).unwrap_or(0),
                        db.last_scan(id).ok().flatten().and_then(|x| x.0),
                    ));
                }
            }
            // Stats + prefs for signed-in users (single pass).
            let mut stats = StatsDto::default();
            if let Some(uid) = uid {
                if !blocked {
                    stats.likes = db.liked_count(uid, &lib_ids).unwrap_or(0);
                    stats.history = db.view_count(uid, &lib_ids).unwrap_or(0);
                }
            }
            let prefs = if blocked || uid.is_none() {
                None
            } else {
                uid.and_then(|u| db.get_user_prefs(u).ok().flatten())
                    .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            };
            Ok((settings, lib_stats, stats, prefs))
        })
        .await;
    let Ok((settings, lib_stats, stats, prefs)) = data else {
        return internal_error("读取会话信息失败");
    };
    let get = |k: &str| settings.get(k).cloned().flatten().unwrap_or_default();
    let maint_on = settings.get("maintenance").and_then(|v| v.as_deref()) == Some("1");
    let blocked = maint_on && !admin;
    let cfg = st.config();
    let custom_flag = st.data_dir.join("brand").join("icon-512.png").exists();
    let brand_name = settings
        .get("brand_name")
        .and_then(|v| v.clone())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| cfg.branding.name.clone());
    let version = get("brand_version");
    let logo = if custom_flag {
        format!("/brand/logo.png?v={version}")
    } else if cfg.branding.logo.starts_with('/') || cfg.branding.logo.starts_with("http") {
        cfg.branding.logo.clone()
    } else {
        "/static/icons/icon.svg".to_string()
    };
    let icon = if custom_flag { format!("/brand/icon-512.png?v={version}") } else { "/static/icons/icon-192.png".to_string() };
    let brand = json!({
        "name": brand_name,
        "tagline": cfg.branding.tagline,
        "logo": logo,
        "icon": icon,
        "version": version,
        "custom": custom_flag,
        "app_version": env!("CARGO_PKG_VERSION"),
    });
    let mut lib_stat_iter = lib_stats.into_iter().peekable();
    let libraries = if blocked {
        vec![]
    } else {
        visible
            .iter()
            .map(|l| {
                let (_, videos, last_scan) = lib_stat_iter
                    .next()
                    .unwrap_or_else(|| (l.id.clone(), 0, None));
                LibDto { id: l.id.clone(), name: l.name.clone(), videos, last_scan }
            })
            .collect::<Vec<_>>()
    };
    // The payload (a link URL, Markdown text, or a browser script) is only sent to users who
    // may actually run the button: an admin_only button must not leak its script to anonymous
    // visitors or regular members through /api/me. Visibility is enforced client-side with the
    // same rule; hiding the payload here is the server-side part of it.
    let custom_btn_admin = get("custom_btn_admin_only") == "1";
    let custom_btn_visible = get("custom_btn_enabled") == "1" && (!custom_btn_admin || admin);
    let custom_button = if custom_btn_visible {
        json!({
            "enabled": true,
            "label": get("custom_btn_label"),
            "kind": get("custom_btn_kind"),
            "payload": get("custom_btn_payload"),
            "admin_only": custom_btn_admin,
        })
    } else {
        // Shape stays stable for the client, but the content is withheld.
        json!({
            "enabled": false,
            "label": get("custom_btn_label"),
            "kind": get("custom_btn_kind"),
            "payload": "",
            "admin_only": custom_btn_admin,
        })
    };
    Json(MeResp {
        user: user.as_ref().map(UserDto::from),
        brand,
        libraries,
        admin,
        stats,
        maintenance: maint_on,
        maintenance_text: get("maintenance_text"),
        registration_open: settings.get("registration_open").and_then(|v| v.as_deref()) != Some("0"),
        splash: settings.get("splash").and_then(|v| v.as_deref()) != Some("0"),
        announcement: get("announcement"),
        custom_button,
        prefs,
    })
    .into_response()
}

#[derive(Deserialize)]
pub(super) struct LoginReq {
    username: String,
    password: String,
}

pub(super) async fn api_login(
    State(st): State<Arc<AppState>>,
    h: HeaderMap,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    ApiJson(req): ApiJson<LoginReq>,
) -> Response {
    if !rate_allow(&st, &format!("login:{}", client_ip(&st, &h, addr)), 10, 60) {
        return too_many_requests();
    }
    // Argon2 verification costs ~50-100ms of CPU; run it (and the DB lookup) off the async workers.
    let username = req.username.clone();
    let password = req.password.clone();
    match st.db_blocking(move |db| auth::login(db, &username, &password)).await {
        Ok((user, token)) => {
            st.activity.info_k(&user.username, "act.login", Vec::new(), "登录");
            (
                StatusCode::OK,
                [(header::SET_COOKIE, session_cookie(&token))],
                Json(json!({ "user": UserDto::from(&user) })),
            )
                .into_response()
        }
        Err(e) => {
            st.activity.warn_k(
                &req.username,
                "act.login_fail",
                vec![e.to_string()],
                format!("登录失败：{}", e),
            );
            (StatusCode::UNAUTHORIZED, Json(json!({ "error": e.to_string() }))).into_response()
        }
    }
}

pub(super) async fn api_register(
    State(st): State<Arc<AppState>>,
    h: HeaderMap,
    ConnectInfo(addr): ConnectInfo<SocketAddr>,
    ApiJson(req): ApiJson<LoginReq>,
) -> Response {
    if !rate_allow(&st, &format!("register:{}", client_ip(&st, &h, addr)), 5, 300) {
        return too_many_requests();
    }
    // Allow initial setup even when registration is disabled (while no accounts exist), so an
    // empty instance can create an administrator. One blocking hop for both reads.
    let allowed = st
        .db_blocking(|db| {
            let open = db.get_setting("registration_open").ok().flatten().as_deref() != Some("0");
            Ok(open || db.user_count().unwrap_or(1) == 0)
        })
        .await
        .unwrap_or(false);
    if !allowed {
        return (StatusCode::FORBIDDEN, Json(json!({ "error": "当前未开放注册" }))).into_response();
    }
    let username = req.username.clone();
    let password = req.password.clone();
    match st.db_blocking(move |db| auth::register(db, &username, &password)).await {
        Ok((user, token)) => {
            st.activity.info_k(&user.username, "act.register", Vec::new(), "注册并登录");
            (
                StatusCode::OK,
                [(header::SET_COOKIE, session_cookie(&token))],
                Json(json!({ "user": UserDto::from(&user) })),
            )
                .into_response()
        }
        Err(e) => (StatusCode::BAD_REQUEST, Json(json!({ "error": e.to_string() }))).into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct ChangePasswordReq {
    old_password: String,
    new_password: String,
}

/// Changes the current user's password (verifies the old password and invalidates other
/// sessions, keeping the current one).
pub(super) async fn api_change_password(
    State(st): State<Arc<AppState>>,
    h: HeaderMap,
    ApiJson(req): ApiJson<ChangePasswordReq>,
) -> Response {
    let Some(user) = current_user(&st, &h).await else {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "请先登录" }))).into_response();
    };
    if req.new_password.chars().count() < 6 {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "密码至少 6 位" }))).into_response();
    }
    let username = user.username.clone();
    let old_pw = req.old_password.clone();
    let new_pw = req.new_password.clone();
    let keep_token = current_token(&h);
    let uid = user.id;
    let outcome = st
        .db_blocking(move |db| {
            let Some((_, hash)) = db.find_user_by_name(&username).ok().flatten() else {
                return Ok(Err("用户不存在"));
            };
            if !auth::verify_password(&old_pw, &hash) {
                return Ok(Err("原密码不正确"));
            }
            let new_hash = auth::hash_password(&new_pw).map_err(|e| anyhow::anyhow!("{e}"))?;
            db.set_user_password(uid, &new_hash)?;
            if let Some(token) = keep_token {
                let _ = db.delete_other_sessions(uid, &token);
            }
            Ok(Ok(()))
        })
        .await;
    match outcome {
        Ok(Ok(())) => {}
        Ok(Err(msg)) => return (StatusCode::BAD_REQUEST, Json(json!({ "error": msg }))).into_response(),
        Err(e) => return internal_error(e),
    }
    st.activity.info_k(&user.username, "act.password", Vec::new(), "修改密码");
    Json(json!({ "ok": true })).into_response()
}

pub(super) fn current_token(h: &HeaderMap) -> Option<String> {
    if let Some(v) = h.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        if let Some(rest) = v.strip_prefix("Bearer ") {
            return Some(rest.trim().to_string());
        }
    }
    let cookie = h.get(header::COOKIE).and_then(|v| v.to_str().ok());
    auth::session_token(cookie)
}

pub(super) async fn api_logout(State(st): State<Arc<AppState>>, h: HeaderMap) -> Response {
    if let Some(u) = current_user(&st, &h).await {
        st.activity.info_k(&u.username, "act.logout", Vec::new(), "退出登录");
    }
    let cookie = h.get(header::COOKIE).and_then(|v| v.to_str().ok()).map(|s| s.to_string());
    if let Some(tok) = auth::session_token(cookie.as_deref()) {
        let _ = st.db_blocking(move |db| db.delete_session(&tok)).await;
    }
    (
        StatusCode::OK,
        [(header::SET_COOKIE, format!("{}=; Path=/; Max-Age=0", auth::SESSION_COOKIE))],
        Json(json!({ "ok": true })),
    )
        .into_response()
}

pub(super) async fn api_prefs_get(State(st): State<Arc<AppState>>, h: HeaderMap) -> Response {
    let Some(user) = current_user(&st, &h).await else {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "请先登录" }))).into_response();
    };
    let uid = user.id;
    let prefs = st
        .db_blocking(move |db| db.get_user_prefs(uid))
        .await
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok());
    Json(json!({ "prefs": prefs })).into_response()
}

pub(super) async fn api_prefs_put(
    State(st): State<Arc<AppState>>,
    h: HeaderMap,
    ApiJson(body): ApiJson<serde_json::Value>,
) -> Response {
    let Some(user) = current_user(&st, &h).await else {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "请先登录" }))).into_response();
    };
    if !body.is_object() {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "偏好格式错误" }))).into_response();
    }
    let text = body.to_string();
    let uid = user.id;
    match st.db_blocking(move |db| db.set_user_prefs(uid, &text)).await {
        Ok(_) => Json(json!({ "ok": true })).into_response(),
        Err(e) => internal_error(e),
    }
}
