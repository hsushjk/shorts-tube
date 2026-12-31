use super::*;


/// Effective branding: config provides defaults; admin page changes (settings table and
/// data/brand/ icons) override them.
pub(super) async fn effective_brand(st: &AppState) -> serde_json::Value {
    let cfg = st.config();
    let (name_setting, version) = st
        .db_blocking(|db| {
            Ok((
                db.get_setting("brand_name").ok().flatten(),
                db.get_setting("brand_version").ok().flatten().unwrap_or_default(),
            ))
        })
        .await
        .unwrap_or((None, String::new()));
    let name = name_setting
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| cfg.branding.name.clone());
    let custom = st.data_dir.join("brand").join("icon-512.png").exists();
    let logo = if custom {
        format!("/brand/logo.png?v={version}")
    } else if cfg.branding.logo.starts_with('/') || cfg.branding.logo.starts_with("http") {
        cfg.branding.logo.clone()
    } else {
        "/static/icons/icon.svg".to_string()
    };
    let icon = if custom { format!("/brand/icon-512.png?v={version}") } else { "/static/icons/icon-192.png".to_string() };
    json!({
        "name": name,
        "tagline": cfg.branding.tagline,
        "logo": logo,
        "icon": icon,
        "version": version,
        "custom": custom,
        "app_version": env!("CARGO_PKG_VERSION"),
    })
}

pub(super) async fn serve_manifest(State(st): State<Arc<AppState>>) -> Response {
    let b = effective_brand(&st).await;
    let v = b["version"].as_str().unwrap_or("").to_string();
    let custom = b["custom"].as_bool().unwrap_or(false);
    let icons = if custom {
        json!([
            { "src": format!("/brand/icon-192.png?v={v}"), "sizes": "192x192", "type": "image/png", "purpose": "any" },
            { "src": format!("/brand/icon-512.png?v={v}"), "sizes": "512x512", "type": "image/png", "purpose": "any" },
            { "src": format!("/brand/icon-512.png?v={v}"), "sizes": "512x512", "type": "image/png", "purpose": "maskable" }
        ])
    } else {
        json!([
            { "src": "/static/icons/icon-192.png", "sizes": "192x192", "type": "image/png", "purpose": "any" },
            { "src": "/static/icons/icon-512.png", "sizes": "512x512", "type": "image/png", "purpose": "any" },
            { "src": "/static/icons/icon-512.png", "sizes": "512x512", "type": "image/png", "purpose": "maskable" }
        ])
    };
    let manifest = json!({
        "name": b["name"],
        "short_name": b["name"],
        "description": b["tagline"],
        "start_url": "/",
        "scope": "/",
        "display": "standalone",
        "orientation": "portrait",
        "background_color": "#0d1117",
        "theme_color": "#0d1117",
        "lang": "zh-CN",
        "icons": icons,
    });
    let mut res = manifest.to_string().into_response();
    res.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static("application/manifest+json"));
    res.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    res
}

pub(super) async fn serve_brand_asset(
    st: &AppState,
    name: &str,
    fallback: &str,
    custom_mime: &'static str,
    fallback_mime: &'static str,
) -> Response {
    let custom = st.data_dir.join("brand").join(name);
    let (bytes, mime) = match tokio::fs::read(&custom).await {
        Ok(b) => (Some(b), custom_mime),
        Err(_) => (
            tokio::fs::read(st.web_dir.join("static").join("icons").join(fallback)).await.ok(),
            fallback_mime,
        ),
    };
    let Some(bytes) = bytes else {
        return (StatusCode::NOT_FOUND, "not found").into_response();
    };
    let mut res = bytes.into_response();
    res.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
    res.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    res
}

pub(super) async fn serve_brand_logo(State(st): State<Arc<AppState>>) -> Response {
    serve_brand_asset(&st, "logo.png", "icon.svg", "image/png", "image/svg+xml").await
}

pub(super) async fn serve_brand_icon_192(State(st): State<Arc<AppState>>) -> Response {
    serve_brand_asset(&st, "icon-192.png", "icon-192.png", "image/png", "image/png").await
}

pub(super) async fn serve_brand_icon_512(State(st): State<Arc<AppState>>) -> Response {
    serve_brand_asset(&st, "icon-512.png", "icon-512.png", "image/png", "image/png").await
}

pub(super) async fn api_admin_branding_get(State(st): State<Arc<AppState>>, h: HeaderMap) -> Response {
    if let Err(r) = require_admin(&st, &h).await {
        return r;
    }
    let cfg = st.config();
    let b = effective_brand(&st).await;
    Json(json!({
        "name": b["name"],
        "tagline": cfg.branding.tagline,
        "logo": b["logo"],
        "version": b["version"],
        "custom": b["custom"],
        "default_name": cfg.branding.name,
    }))
    .into_response()
}

#[derive(Deserialize)]
pub(super) struct BrandingReq {
    name: Option<String>,
    #[serde(default)]
    tagline: Option<String>,
    logo_data_url: Option<String>,
}

/// Rounds the corners of generated square icons (preserving alpha) for the sidebar logo and PWA icons.
pub(super) fn round_corners(mut img: image::RgbaImage, radius: f32) -> image::RgbaImage {
    let (w, h) = img.dimensions();
    let r = radius.min(w as f32 / 2.0).min(h as f32 / 2.0);
    for y in 0..h {
        for x in 0..w {
            let fx = x as f32 + 0.5;
            let fy = y as f32 + 0.5;
            let cx = if fx < r { r } else if fx > w as f32 - r { w as f32 - r } else { fx };
            let cy = if fy < r { r } else if fy > h as f32 - r { h as f32 - r } else { fy };
            let dx = fx - cx;
            let dy = fy - cy;
            let dist = (dx * dx + dy * dy).sqrt();
            if dist > r {
                let a = (r - dist + 0.5).clamp(0.0, 1.0);
                let p = img.get_pixel_mut(x, y);
                p.0[3] = (p.0[3] as f32 * a).round() as u8;
            }
        }
    }
    img
}

pub(super) async fn api_admin_branding_put(
    State(st): State<Arc<AppState>>,
    h: HeaderMap,
    ApiJson(req): ApiJson<BrandingReq>,
) -> Response {
    if let Err(r) = require_admin(&st, &h).await {
        return r;
    }
    if let Some(name) = req.name {
        let name = name.trim().to_string();
        if name.chars().count() > 40 {
            return (StatusCode::BAD_REQUEST, Json(json!({ "error": "名称过长（最多 40 字）" }))).into_response();
        }
        if let Err(e) = st.db_blocking(move |db| db.set_setting("brand_name", name.as_str())).await {
            return internal_error(e);
        }
    }
    if let Some(tagline) = req.tagline {
        let tagline = tagline.trim().to_string();
        if tagline.chars().count() > 120 {
            return (StatusCode::BAD_REQUEST, Json(json!({ "error": "副标题过长（最多 120 字）" }))).into_response();
        }
        let mut cfg = (*st.config()).clone();
        cfg.branding.tagline = tagline;
        if let Err(e) = persist_config(&st, &cfg) {
            return internal_error(e);
        }
    }
    if let Some(data_url) = req.logo_data_url {
        let Some((head, b64)) = data_url.split_once(',') else {
            return (StatusCode::BAD_REQUEST, Json(json!({ "error": "图片数据格式错误" }))).into_response();
        };
        if !head.starts_with("data:image/") {
            return (StatusCode::BAD_REQUEST, Json(json!({ "error": "只支持图片文件" }))).into_response();
        }
        let bytes = match base64::engine::general_purpose::STANDARD.decode(b64.trim()) {
            Ok(b) => b,
            Err(_) => {
                return (StatusCode::BAD_REQUEST, Json(json!({ "error": "图片解码失败" }))).into_response();
            }
        };
        if bytes.len() > 4 * 1024 * 1024 {
            return (StatusCode::BAD_REQUEST, Json(json!({ "error": "图片太大（最大 4MB）" }))).into_response();
        }
        let data_dir = st.data_dir.clone();
        let out = tokio::task::spawn_blocking(move || -> Result<(), String> {
            let img = image::load_from_memory(&bytes).map_err(|_| "无法识别的图片".to_string())?;
            let dir = data_dir.join("brand");
            std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
            let write = |name: &str, size: u32| -> Result<(), String> {
                let resized = img.resize_to_fill(size, size, image::imageops::FilterType::Lanczos3).to_rgba8();
                let rounded = round_corners(resized, size as f32 * 0.22);
                rounded.save_with_format(dir.join(name), image::ImageFormat::Png).map_err(|e| e.to_string())
            };
            write("icon-512.png", 512)?;
            write("icon-192.png", 192)?;
            write("logo.png", 256)?;
            Ok(())
        })
        .await;
        match out {
            Ok(Ok(())) => {
                let v = chrono::Utc::now().timestamp_millis().to_string();
                let _ = st.db_blocking(move |db| db.set_setting("brand_version", v.as_str())).await;
            }
            Ok(Err(e)) => return (StatusCode::BAD_REQUEST, Json(json!({ "error": e }))).into_response(),
            Err(e) => return internal_error(e),
        }
    }
    let b = effective_brand(&st).await;
    Json(json!({ "ok": true, "name": b["name"], "logo": b["logo"], "version": b["version"], "custom": b["custom"] }))
        .into_response()
}

pub(super) async fn api_admin_branding_reset(State(st): State<Arc<AppState>>, h: HeaderMap) -> Response {
    if let Err(r) = require_admin(&st, &h).await {
        return r;
    }
    let dir = st.data_dir.join("brand");
    if dir.exists() {
        if let Err(e) = tokio::fs::remove_dir_all(&dir).await {
            return internal_error(e);
        }
    }
    let _ = st.db_blocking(|db| db.set_setting("brand_version", "")).await;
    Json(json!({ "ok": true, "brand": effective_brand(&st).await })).into_response()
}
