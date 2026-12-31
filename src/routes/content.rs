use super::*;


pub(super) async fn api_libraries(State(st): State<Arc<AppState>>, h: HeaderMap) -> Response {
    let user = current_user(&st, &h).await;
    let visible = st.visible_libraries(user.as_ref());
    let ids: Vec<String> = visible.iter().map(|l| l.id.clone()).collect();
    // One blocking hop for the whole list: media_count is a real COUNT(*) per library.
    let counts = st.db_blocking(move |db| {
        ids.iter().map(|id| db.media_count(id)).collect::<anyhow::Result<Vec<_>>>()
    }).await.unwrap_or_default();
    let libs = visible
        .iter()
        .enumerate()
        .map(|(i, l)| json!({
            "id": l.id,
            "name": l.name,
            "videos": counts.get(i).copied().unwrap_or(0),
            "root_exists": StdPath::new(&l.path).exists(),
        }))
        .collect::<Vec<_>>();
    Json(json!({ "libraries": libs })).into_response()
}

/// Upper bound for OFFSET paging. Beyond this the feed cursor must be used, so a deep page
/// cannot scan tens of thousands of rows (1.35 s at offset=90000 on the reference dataset).
const MAX_OFFSET: usize = 5000;

#[derive(Deserialize)]
pub(super) struct FeedQuery {
    /// Shuffle seed (u32, exactly representable in JS); randomly generated when omitted and returned in the response.
    seed: Option<u32>,
    limit: Option<usize>,
    offset: Option<usize>,
    /// Cursor (`{rank}:{id}` from the previous response's next_cursor); when set, offset is
    /// ignored and results resume after it.
    cursor: Option<String>,
    library: Option<String>,
    /// Restrict to this folder and its subdirectories; omitted or empty = all.
    folder: Option<String>,
}

pub(super) fn parse_cursor(raw: &str) -> Option<(i64, i64)> {
    let (r, i) = raw.split_once(':')?;
    Some((r.parse::<i64>().ok()?, i.parse::<i64>().ok()?))
}

pub(super) async fn api_feed(State(st): State<Arc<AppState>>, h: HeaderMap, ApiQuery(q): ApiQuery<FeedQuery>) -> Response {
    let user = current_user(&st, &h).await;
    let cfg = st.config();
    let allowed: Vec<String> = st
        .visible_libraries(user.as_ref())
        .iter()
        .filter(|l| q.library.as_deref().map(|x| x == l.id).unwrap_or(true))
        .map(|l| l.id.clone())
        .collect();
    let cursor = match q.cursor.as_deref() {
        Some(raw) => match parse_cursor(raw) {
            Some(c) if q.seed.is_some() => Some(c),
            _ => {
                return (StatusCode::BAD_REQUEST, Json(json!({ "error": "请求参数不合法" }))).into_response();
            }
        },
        None => None,
    };
    let seed = q.seed.unwrap_or_else(|| fastrand::u32(..));
    let limit = q.limit.unwrap_or(20).clamp(1, 60);
    let offset = q.offset.unwrap_or(0);
    if offset > MAX_OFFSET {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "分页偏移过大，请使用 cursor 继续翻页" }))).into_response();
    }
    // Folder scope: an empty string means no filtering (all).
    let folder = q.folder.as_deref().filter(|f| !f.is_empty());
    // SQLite is blocking: run the query on the blocking pool so a slow deep page cannot stall
    // every other request on the async worker.
    let db = st.db.clone();
    let scope = folder.map(|f| f.to_string());
    let result = tokio::task::spawn_blocking(move || match cursor {
        Some(after) => db.feed_page_after(&allowed, scope.as_deref(), seed, limit, after),
        None => db.feed_page(&allowed, scope.as_deref(), seed, limit, offset),
    })
    .await
    .unwrap_or_else(|e| Err(anyhow::anyhow!("查询任务失败：{e}")));
    match result {
        Ok(rows) => {
            let full = rows.len() == limit;
            let next_cursor = if full {
                rows.last().map(|v| format!("{}:{}", media_rank(seed, v.id), v.id))
            } else {
                None
            };
            let mut page: Vec<VideoDto> = rows.into_iter().map(|v| to_dto(&cfg, v)).collect();
            fill_progress(&st, user.as_ref(), &mut page).await;
            Json(json!({ "videos": page, "seed": seed, "next_cursor": next_cursor })).into_response()
        }
        Err(e) => internal_error(e),
    }
}

#[derive(Deserialize)]
pub(super) struct SearchQuery {
    q: String,
    limit: Option<usize>,
    offset: Option<usize>,
    /// Cursor `{mtime}:{id}` from the previous response's next_cursor.
    cursor: Option<String>,
}

pub(super) async fn api_search(State(st): State<Arc<AppState>>, h: HeaderMap, ApiQuery(q): ApiQuery<SearchQuery>) -> Response {
    let user = current_user(&st, &h).await;
    let cfg = st.config();
    let allowed: Vec<String> = st.visible_libraries(user.as_ref()).iter().map(|l| l.id.clone()).collect();
    let needle = q.q.trim().to_lowercase();
    if needle.is_empty() {
        return Json(json!({ "videos": [], "total": 0 })).into_response();
    }
    // Convert libraries matched by name into an id list for SQL filtering.
    let name_hit_libs: Vec<String> = cfg
        .libraries
        .iter()
        .filter(|l| l.name.to_lowercase().contains(&needle))
        .map(|l| l.id.clone())
        .collect();
    let limit = q.limit.unwrap_or(50).clamp(1, 200);
    let offset = q.offset.unwrap_or(0);
    if offset > MAX_OFFSET {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "分页偏移过大，请使用 cursor 继续翻页" }))).into_response();
    }
    let cursor = match q.cursor.as_deref() {
        Some(raw) => match parse_cursor(raw) {
            Some(c) => Some(c),
            None => {
                return (StatusCode::BAD_REQUEST, Json(json!({ "error": "请求参数不合法" }))).into_response();
            }
        },
        None => None,
    };
    let db = st.db.clone();
    let needle_c = needle.clone();
    let allowed_c = allowed.clone();
    let hits_c = name_hit_libs.clone();
    let result = tokio::task::spawn_blocking(move || match cursor {
        Some(after) => db.search_page_after(&allowed_c, &hits_c, &needle_c, limit, after),
        None => db.search_page(&allowed_c, &hits_c, &needle_c, limit, offset),
    })
    .await
    .unwrap_or_else(|e| Err(anyhow::anyhow!("查询任务失败：{e}")));
    match result {
        Ok((rows, total)) => {
            let full = rows.len() == limit;
            let next_cursor = if full {
                rows.last().map(|v| format!("{}:{}", v.mtime, v.id))
            } else {
                None
            };
            let mut page: Vec<VideoDto> = rows.into_iter().map(|v| to_dto(&cfg, v)).collect();
            fill_progress(&st, user.as_ref(), &mut page).await;
            Json(json!({ "videos": page, "total": total, "next_cursor": next_cursor })).into_response()
        }
        Err(e) => internal_error(e),
    }
}

pub(super) async fn api_folders(State(st): State<Arc<AppState>>, h: HeaderMap) -> Response {
    let user = current_user(&st, &h).await;
    let cfg = st.config();
    let allowed: Vec<String> = st.visible_libraries(user.as_ref()).iter().map(|l| l.id.clone()).collect();
    let counts = match st.db_blocking(move |db| db.folder_counts(&allowed)).await {
        Ok(r) => r,
        Err(e) => return internal_error(e),
    };
    // (library_id, folder) -> direct video count in the folder.
    let mut direct: std::collections::BTreeMap<(String, String), i64> = Default::default();
    for (lib, folder, count) in counts {
        direct.insert((lib, folder), count);
    }
    // Folder tree: each folder's total = its own count + all descendant counts.
    let mut out = Vec::new();
    for ((lib, folder), count) in direct.iter() {
        let lib_name = cfg
            .libraries
            .iter()
            .find(|l| l.id == *lib)
            .map(|l| l.name.clone())
            .unwrap_or_else(|| lib.clone());
        let prefix = format!("{}/", folder);
        let total: i64 = direct
            .iter()
            .filter(|((l2, f2), _)| l2 == lib && (f2 == folder || (f2.starts_with(&prefix) && !folder.is_empty())))
            .map(|(_, c)| *c)
            .sum();
        let name = if folder.is_empty() {
            lib_name.clone()
        } else {
            folder.rsplit('/').next().unwrap_or(folder).to_string()
        };
        out.push(json!({
            "library_id": lib,
            "library_name": lib_name,
            "name": name,
            "path": folder,
            "parent": if folder.contains('/') {
                folder.rsplit_once('/').map(|(p, _)| p.to_string()).unwrap_or_default()
            } else {
                String::new()
            },
            "direct": count,
            "total": total,
        }));
    }
    Json(json!({ "folders": out })).into_response()
}

#[derive(Deserialize)]
pub(super) struct CategoryQuery {
    folder: String,
    library: Option<String>,
    limit: Option<usize>,
    offset: Option<usize>,
    seed: Option<u32>,
}

pub(super) async fn api_category(State(st): State<Arc<AppState>>, h: HeaderMap, ApiQuery(q): ApiQuery<CategoryQuery>) -> Response {
    let user = current_user(&st, &h).await;
    let cfg = st.config();
    let allowed: Vec<String> = st
        .visible_libraries(user.as_ref())
        .iter()
        .filter(|l| q.library.as_deref().map(|x| x == l.id).unwrap_or(true))
        .map(|l| l.id.clone())
        .collect();
    let seed = q.seed.unwrap_or_else(|| fastrand::u32(..));
    let limit = q.limit.unwrap_or(20).clamp(1, 60);
    let offset = q.offset.unwrap_or(0);
    if offset > MAX_OFFSET {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "分页偏移过大，请使用 cursor 继续翻页" }))).into_response();
    }
    // An empty string denotes the library root (direct files); otherwise match the subtree.
    let folder = q.folder.clone();
    let result = st.db_blocking(move |db| db.feed_page(&allowed, Some(folder.as_str()), seed, limit, offset)).await;
    match result {
        Ok(rows) => {
            let mut page: Vec<VideoDto> = rows.into_iter().map(|v| to_dto(&cfg, v)).collect();
            fill_progress(&st, user.as_ref(), &mut page).await;
            Json(json!({ "videos": page, "seed": seed })).into_response()
        }
        Err(e) => internal_error(e),
    }
}

#[derive(Deserialize)]
pub(super) struct LikesQuery {
    limit: Option<usize>,
    offset: Option<usize>,
}

pub(super) async fn api_likes(State(st): State<Arc<AppState>>, h: HeaderMap, ApiQuery(q): ApiQuery<LikesQuery>) -> Response {
    let Some(user) = current_user(&st, &h).await else {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "请先登录" }))).into_response();
    };
    let cfg = st.config();
    let allowed: Vec<String> = st.visible_libraries(Some(&user)).iter().map(|l| l.id.clone()).collect();
    let limit = q.limit.unwrap_or(24).clamp(1, 200);
    let offset = q.offset.unwrap_or(0);
    if offset > MAX_OFFSET {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "分页偏移过大，请使用 cursor 继续翻页" }))).into_response();
    }
    let uid = user.id;
    let result = st.db_blocking(move |db| {
        let total = db.liked_count(uid, &allowed)?;
        let rows = db.liked_media_page(uid, &allowed, limit, offset)?;
        Ok((total, rows))
    }).await;
    match result {
        Ok((total, rows)) => {
            let mut videos: Vec<VideoDto> = rows.into_iter().map(|v| to_dto(&cfg, v)).collect();
            fill_progress(&st, Some(&user), &mut videos).await;
            Json(json!({ "videos": videos, "total": total, "limit": limit, "offset": offset })).into_response()
        }
        Err(e) => internal_error(e),
    }
}

#[derive(Deserialize)]
pub(super) struct HistoryQuery {
    limit: Option<usize>,
    offset: Option<usize>,
}

pub(super) async fn api_history(State(st): State<Arc<AppState>>, h: HeaderMap, ApiQuery(q): ApiQuery<HistoryQuery>) -> Response {
    let Some(user) = current_user(&st, &h).await else {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "请先登录" }))).into_response();
    };
    let cfg = st.config();
    let allowed: Vec<String> = st.visible_libraries(Some(&user)).iter().map(|l| l.id.clone()).collect();
    let limit = q.limit.unwrap_or(24).clamp(1, 200);
    let offset = q.offset.unwrap_or(0);
    if offset > MAX_OFFSET {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "分页偏移过大，请使用 cursor 继续翻页" }))).into_response();
    }
    let uid = user.id;
    let result = st.db_blocking(move |db| {
        let total = db.view_count(uid, &allowed)?;
        let rows = db.viewed_media_page(uid, &allowed, limit, offset)?;
        Ok((total, rows))
    }).await;
    match result {
        Ok((total, rows)) => {
            let mut dtos: Vec<VideoDto> = rows
                .into_iter()
                .map(|(v, ts)| {
                    let mut dto = to_dto(&cfg, v);
                    dto.viewed_at = Some(ts);
                    dto
                })
                .collect();
            fill_progress(&st, Some(&user), &mut dtos).await;
            let videos: Vec<serde_json::Value> = dtos
                .into_iter()
                .map(|dto| serde_json::to_value(dto).unwrap())
                .collect();
            Json(json!({ "videos": videos, "total": total, "limit": limit, "offset": offset })).into_response()
        }
        Err(e) => internal_error(e),
    }
}

#[derive(Deserialize)]
pub(super) struct DeleteReq {
    ids: Vec<i64>,
}

/// Keeps batch deletes inside SQLite's bound-variable limit and blocks oversized requests.
const MAX_DELETE_IDS: usize = 1000;

fn valid_delete_ids(req: &DeleteReq) -> bool {
    !req.ids.is_empty() && req.ids.len() <= MAX_DELETE_IDS
}

pub(super) async fn api_likes_delete(
    State(st): State<Arc<AppState>>,
    h: HeaderMap,
    ApiJson(req): ApiJson<DeleteReq>,
) -> Response {
    let Some(user) = current_user(&st, &h).await else {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "请先登录" }))).into_response();
    };
    if !valid_delete_ids(&req) {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "请求参数不合法" }))).into_response();
    }
    let allowed: Vec<String> = st
        .visible_libraries(Some(&user))
        .iter()
        .map(|l| l.id.clone())
        .collect();
    let uid = user.id;
    let ids = req.ids.clone();
    let result = st.db_blocking(move |db| {
        let deleted = db.delete_likes(uid, &ids)?;
        let likes = db.liked_count(uid, &allowed)?;
        Ok((deleted, likes))
    }).await;
    match result {
        Ok((deleted, likes)) => Json(json!({ "deleted": deleted, "likes": likes })).into_response(),
        Err(e) => internal_error(e),
    }
}

pub(super) async fn api_history_delete(
    State(st): State<Arc<AppState>>,
    h: HeaderMap,
    ApiJson(req): ApiJson<DeleteReq>,
) -> Response {
    let Some(user) = current_user(&st, &h).await else {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "请先登录" }))).into_response();
    };
    if !valid_delete_ids(&req) {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "请求参数不合法" }))).into_response();
    }
    let uid = user.id;
    let ids = req.ids.clone();
    match st.db_blocking(move |db| db.delete_views(uid, &ids)).await {
        Ok(n) => Json(json!({ "deleted": n })).into_response(),
        Err(e) => internal_error(e),
    }
}

#[derive(Deserialize)]
pub(super) struct LikeReq {
    media_id: i64,
}

pub(super) async fn api_media_one(State(st): State<Arc<AppState>>, h: HeaderMap, AxPath(id): AxPath<i64>) -> Response {
    let user = current_user(&st, &h).await;
    let cfg = st.config();
    match authorized_ready_media(&st, user.as_ref(), id).await {
        Some((media, _)) => {
            let mut one = vec![to_dto(&cfg, media)];
            fill_progress(&st, user.as_ref(), &mut one).await;
            Json(json!({ "video": one.remove(0) })).into_response()
        }
        None => (StatusCode::NOT_FOUND, Json(json!({ "error": "视频不存在" }))).into_response(),
    }
}

pub(super) async fn api_like(State(st): State<Arc<AppState>>, h: HeaderMap, ApiJson(req): ApiJson<LikeReq>) -> Response {
    let Some(user) = current_user(&st, &h).await else {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "请先登录" }))).into_response();
    };
    let mid = req.media_id;
    let Some(media) = st.db_blocking(move |db| db.get_media(mid)).await.ok().flatten() else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "视频不存在" }))).into_response();
    };
    // Likes are only allowed on videos from visible libraries.
    let visible: Vec<String> = st.visible_libraries(Some(&user)).iter().map(|l| l.id.clone()).collect();
    if !visible.contains(&media.library_id) {
        return (StatusCode::FORBIDDEN, Json(json!({ "error": "无权访问" }))).into_response();
    }
    let uid = user.id;
    let mid = req.media_id;
    match st.db_blocking(move |db| db.toggle_like(uid, mid)).await {
        Ok(liked) => {
            let title = media.file_name.rsplit_once('.').map(|(s, _)| s).unwrap_or(&media.file_name);
            if liked {
                st.activity.info_k(&user.username, "act.like", vec![title.to_string()], format!("收藏视频「{}」", title));
            } else {
                st.activity.info_k(&user.username, "act.unlike", vec![title.to_string()], format!("取消收藏视频「{}」", title));
            }
            Json(json!({ "liked": liked })).into_response()
        }
        Err(e) => internal_error(e),
    }
}

pub(super) async fn api_view(State(st): State<Arc<AppState>>, h: HeaderMap, ApiJson(req): ApiJson<LikeReq>) -> Response {
    if let Some(user) = current_user(&st, &h).await {
        // Only record videos visible to the user; invisible or nonexistent ids are ignored.
        let visible: Vec<String> = st
            .visible_libraries(Some(&user))
            .iter()
            .map(|l| l.id.clone())
            .collect();
        let mid = req.media_id;
        if let Ok(Some(media)) = st.db_blocking(move |db| db.get_media(mid)).await {
            if visible.iter().any(|id| id == &media.library_id) {
                let uid = user.id;
                let mid = req.media_id;
                let _ = st.db_blocking(move |db| db.record_view(uid, mid)).await;
                let title = media.file_name.rsplit_once('.').map(|(s, _)| s).unwrap_or(&media.file_name);
                st.activity.info_k(&user.username, "act.play", vec![title.to_string()], format!("播放视频「{}」", title));
            }
        }
    } else {
        // Anonymous visitors watching a video are part of the activity feed too.
        let mid = req.media_id;
        if let Ok(Some(media)) = st.db_blocking(move |db| db.get_media(mid)).await {
            let visible: Vec<String> = st
                .visible_libraries(None)
                .iter()
                .map(|l| l.id.clone())
                .collect();
            if visible.iter().any(|id| id == &media.library_id) {
                let title = media.file_name.rsplit_once('.').map(|(s, _)| s).unwrap_or(&media.file_name);
                st.activity.info_k("访客", "act.play", vec![title.to_string()], format!("播放视频「{}」", title));
            }
        }
    }
    Json(json!({ "ok": true })).into_response()
}

pub(super) async fn api_announcement(State(st): State<Arc<AppState>>) -> Response {
    let text = st.db_blocking(|db| db.get_setting("announcement")).await.ok().flatten().unwrap_or_default();
    Json(json!({ "text": text })).into_response()
}
