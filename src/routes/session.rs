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

/// Sidebar custom button (global, applies to all devices).
pub(super) fn custom_button_json(st: &AppState) -> serde_json::Value {
    let get = |k: &str| st.db.get_setting(k).ok().flatten().unwrap_or_default();
    json!({
        "enabled": get("custom_btn_enabled") == "1",
        "label": get("custom_btn_label"),
        "kind": get("custom_btn_kind"),
        "payload": get("custom_btn_payload"),
        "admin_only": get("custom_btn_admin_only") == "1",
    })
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
pub(super) async fn api_pipeline(State(st): State<Arc<AppState>>) -> Response {
    let p = st.pipeline.snapshot();
    Json(json!({
        "running": p.running,
        "auto": p.auto,
        "phase": p.phase,
        "message": p.message,
        "pending_left": p.pending_left,
    }))
    .into_response()
}

pub(super) async fn api_me(State(st): State<Arc<AppState>>, h: HeaderMap) -> Response {
    let user = current_user(&st, &h);
    let admin = user.as_ref().map(auth::is_admin).unwrap_or(false);
    let maint_on = st.db.get_setting("maintenance").ok().flatten().as_deref() == Some("1");
    let announcement = st.db.get_setting("announcement").ok().flatten().unwrap_or_default();
    let maintenance_text = st.db.get_setting("maintenance_text").ok().flatten().unwrap_or_default();
    let registration_open = st.db.get_setting("registration_open").ok().flatten().as_deref() != Some("0");
    let splash = st.db.get_setting("splash").ok().flatten().as_deref() != Some("0");
    let blocked = maint_on && !admin;
    let libs = if blocked { vec![] } else { st.visible_libraries(user.as_ref()) };
    let libraries = libs
        .iter()
        .map(|l| LibDto {
            id: l.id.clone(),
            name: l.name.clone(),
            videos: st.db.media_count(&l.id).unwrap_or(0),
            last_scan: st.db.last_scan(&l.id).ok().flatten().and_then(|x| x.0),
        })
        .collect::<Vec<_>>();
    let mut stats = StatsDto::default();
    if let (Some(u), false) = (user.as_ref(), blocked) {
        let allowed: Vec<String> = libs.iter().map(|l| l.id.clone()).collect();
        stats.likes = st.db.liked_count(u.id, &allowed).unwrap_or(0);
        stats.history = st.db.view_count(u.id, &allowed).unwrap_or(0);
    }
    let prefs = if blocked {
        None
    } else {
        user.as_ref()
            .and_then(|u| st.db.get_user_prefs(u.id).ok().flatten())
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
    };
    Json(MeResp {
        user: user.as_ref().map(UserDto::from),
        brand: effective_brand(&st),
        libraries,
        admin,
        stats,
        maintenance: maint_on,
        maintenance_text,
        registration_open,
        splash,
        announcement,
        custom_button: custom_button_json(&st),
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
    let open = st.db.get_setting("registration_open").ok().flatten().as_deref() != Some("0");
    // Allow initial setup even when registration is disabled (while no accounts exist), so an
    // empty instance can create an administrator.
    if !open && st.db.user_count().unwrap_or(1) > 0 {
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
    let Some(user) = current_user(&st, &h) else {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "请先登录" }))).into_response();
    };
    if req.new_password.chars().count() < 6 {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "密码至少 6 位" }))).into_response();
    }
    let hash = match st.db.find_user_by_name(&user.username).ok().flatten() {
        Some((_, h)) => h,
        None => return (StatusCode::BAD_REQUEST, Json(json!({ "error": "用户不存在" }))).into_response(),
    };
    if !auth::verify_password(&req.old_password, &hash) {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "原密码不正确" }))).into_response();
    }
    let new_hash = match auth::hash_password(&req.new_password) {
        Ok(h) => h,
        Err(e) => return internal_error(e),
    };
    if let Err(e) = st.db.set_user_password(user.id, &new_hash) {
        return internal_error(e);
    }
    if let Some(token) = current_token(&h) {
        let _ = st.db.delete_other_sessions(user.id, &token);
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
    if let Some(u) = current_user(&st, &h) {
        st.activity.info_k(&u.username, "act.logout", Vec::new(), "退出登录");
    }
    let cookie = h.get(header::COOKIE).and_then(|v| v.to_str().ok());
    if let Some(tok) = auth::session_token(cookie) {
        let _ = st.db.delete_session(&tok);
    }
    (
        StatusCode::OK,
        [(header::SET_COOKIE, format!("{}=; Path=/; Max-Age=0", auth::SESSION_COOKIE))],
        Json(json!({ "ok": true })),
    )
        .into_response()
}

pub(super) async fn api_prefs_get(State(st): State<Arc<AppState>>, h: HeaderMap) -> Response {
    let Some(user) = current_user(&st, &h) else {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "请先登录" }))).into_response();
    };
    let prefs = st
        .db
        .get_user_prefs(user.id)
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
    let Some(user) = current_user(&st, &h) else {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "请先登录" }))).into_response();
    };
    if !body.is_object() {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "偏好格式错误" }))).into_response();
    }
    let text = body.to_string();
    match st.db.set_user_prefs(user.id, &text) {
        Ok(_) => Json(json!({ "ok": true })).into_response(),
        Err(e) => internal_error(e),
    }
}
