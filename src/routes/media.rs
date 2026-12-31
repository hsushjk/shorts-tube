use super::*;


/// Resolves a visible media row and its absolute path. The DB lookup runs on the blocking pool;
/// visibility comes from config, so the rest stays synchronous.
pub(super) async fn authorized_media(st: &AppState, user: Option<&User>, media_id: i64) -> Option<(VideoRow, PathBuf)> {
    let media = match st.db_blocking(move |db| db.get_media(media_id)).await {
        // DB error -> treat as not found (Option::None).
        Ok(Some(row)) => row,
        _ => return None,
    };
    let visible_ids: Vec<String> = st.visible_libraries(user).iter().map(|l| l.id.clone()).collect();
    if !visible_ids.contains(&media.library_id) {
        return None;
    }
    let root = st.video_root(&media.library_id)?;
    let path = root.join(&media.rel_path);
    Some((media, path))
}

/// Same as `authorized_media`, but also hides entries that are not published yet (pending/retired)
/// unless the caller is an administrator. Media streams report "still transcoding" themselves.
pub(super) async fn authorized_ready_media(st: &AppState, user: Option<&User>, media_id: i64) -> Option<(VideoRow, PathBuf)> {
    let (media, path) = authorized_media(st, user, media_id).await?;
    if media.status != crate::db::STATUS_READY && !user.map(crate::auth::is_admin).unwrap_or(false) {
        return None;
    }
    Some((media, path))
}

pub(super) async fn stream_video(State(st): State<Arc<AppState>>, h: HeaderMap, AxPath(id): AxPath<i64>) -> Response {
    let user = current_user(&st, &h).await;
    let Some((media, path)) = authorized_media(&st, user.as_ref(), id).await else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "视频不存在" }))).into_response();
    };
    // Entries waiting for conversion are not listed anywhere; direct requests get a clear answer.
    let admin = user.as_ref().map(crate::auth::is_admin).unwrap_or(false);
    if media.status != crate::db::STATUS_READY && !admin {
        return (
            StatusCode::CONFLICT,
            Json(json!({ "error": "该视频正在转码，完成后可播放", "pending": true })),
        )
            .into_response();
    }
    serve_file_range(&path, &h).await
}

#[derive(Deserialize)]
pub(super) struct ProgressReq {
    media_id: i64,
    position: f64,
    #[serde(default)]
    duration: f64,
}

/// Saves a resume position (signed-in users only; positions near the start or end are not stored).
pub(super) async fn api_progress(State(st): State<Arc<AppState>>, h: HeaderMap, ApiJson(req): ApiJson<ProgressReq>) -> Response {
    let Some(user) = current_user(&st, &h).await else {
        return (StatusCode::UNAUTHORIZED, Json(json!({ "error": "请先登录" }))).into_response();
    };
    if !req.position.is_finite() || !req.duration.is_finite() || req.position < 0.0 {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "请求参数不合法" }))).into_response();
    }
    let Some((media, _)) = authorized_media(&st, Some(&user), req.media_id).await else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "视频不存在" }))).into_response();
    };
    let pos = req.position.min(86400.0);
    let dur = req.duration.clamp(0.0, 86400.0);
    // Without a known duration we cannot tell whether the position is near the end, so we keep
    // the request but do not persist a bookmark (a 0-minute "resume" would be wrong).
    if dur <= 0.0 {
        return Json(json!({ "ok": true, "saved": false })).into_response();
    }
    // Ignore positions within 2 seconds of the start or end, and clear any existing bookmark.
    if pos < 2.0 || pos > dur - 2.0 {
        let uid = user.id;
    let mid = media.id;
    let _ = st.db_blocking(move |db| db.delete_progress(uid, mid)).await;
        return Json(json!({ "ok": true, "saved": false })).into_response();
    }
    let uid = user.id;
    let mid = media.id;
    match st.db_blocking(move |db| db.set_progress(uid, mid, pos, dur)).await {
        Ok(()) => Json(json!({ "ok": true, "saved": true })).into_response(),
        Err(e) => internal_error(e),
    }
}

pub(super) async fn get_poster(State(st): State<Arc<AppState>>, h: HeaderMap, AxPath(id): AxPath<i64>) -> Response {
    let user = current_user(&st, &h).await;
    let Some((_media, src_path)) = authorized_ready_media(&st, user.as_ref(), id).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let thumb = st.thumb_path(id);
    if !thumb.exists() && !crate::thumbs::failed_marker(&thumb).exists() {
        // Request for a video without a cover yet: extract a frame on demand so the user does not see a blank tile.
        // If a previous extraction failed (a .failed marker exists), return 404 without running ffmpeg again.
        // A background worker may already be extracting this cover; wait for it instead of starting another ffmpeg.
        let width = st.config().media.thumb_width;
        let (p, t) = (src_path.clone(), thumb.clone());
        if crate::thumbs::claim_thumb(&st, id) {
            // Bounded by `media.thumb_workers`: without this a first feed load after a scan would
            // start one ffmpeg per visible tile and thrash the media disk.
            let _permit = st.thumb_gate.clone().acquire_owned().await.ok();
            let ok = tokio::task::spawn_blocking(move || crate::thumbs::make_thumb(&p, &t, width))
                .await
                .unwrap_or(false);
            crate::thumbs::release_thumb(&st, id);
            if ok {
                let _ = st.db_blocking(move |db| db.set_thumb_ready(id)).await;
            }
        } else {
            for _ in 0..40 {
                tokio::time::sleep(Duration::from_millis(100)).await;
                if thumb.exists() || crate::thumbs::failed_marker(&thumb).exists() {
                    break;
                }
            }
        }
    }
    match tokio::fs::read(&thumb).await {
        Ok(bytes) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "image/jpeg"),
                (header::CACHE_CONTROL, "private, max-age=86400"),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

#[derive(Deserialize)]
pub(super) struct TrackQuery {
    track: Option<usize>,
}

/// Resolves the absolute path of a subtitle track (by its index in the stored subs list;
/// legacy data without subs falls back to probing .ass).
pub(super) fn sub_track_path(_st: &AppState, media: &VideoRow, video_path: &StdPath, idx: usize) -> Option<PathBuf> {
    let tracks = subs::parse_subs(&media.subs);
    let dir = video_path.parent()?;
    if tracks.is_empty() {
        return ass_for(video_path);
    }
    let t = tracks.get(idx)?;
    Some(dir.join(&t.file))
}

pub(super) async fn get_ass(
    State(st): State<Arc<AppState>>,
    h: HeaderMap,
    AxPath(id): AxPath<i64>,
    ApiQuery(q): ApiQuery<TrackQuery>,
) -> Response {
    let user = current_user(&st, &h).await;
    let Some((media, path)) = authorized_ready_media(&st, user.as_ref(), id).await else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "视频不存在" }))).into_response();
    };
    let tracks = subs::parse_subs(&media.subs);
    // Legacy data (empty subs but has_ass true): fall back to probing .ass in the same directory and ignore track.
    if tracks.is_empty() {
        if !media.has_ass {
            return (StatusCode::NOT_FOUND, Json(json!({ "error": "没有弹幕文件" }))).into_response();
        }
        let Some(ass) = ass_for(&path) else {
            return (StatusCode::NOT_FOUND, Json(json!({ "error": "没有弹幕文件" }))).into_response();
        };
        return match read_subtitle(&ass).await {
            Ok(bytes) => (
                StatusCode::OK,
                [
                    (header::CONTENT_TYPE, "text/x-ssa; charset=utf-8"),
                    (header::CACHE_CONTROL, "private, max-age=3600"),
                ],
                bytes,
            )
                .into_response(),
            Err(_) => (StatusCode::NOT_FOUND, Json(json!({ "error": "没有弹幕文件" }))).into_response(),
        };
    }
    let idx = match q.track {
        Some(i) => i,
        // No explicit track: use the biggest ASS file (the richest danmaku), matching the
        // player's "largest wins" rule for multiple sidecars.
        None => match tracks
            .iter()
            .enumerate()
            .filter(|(_, t)| t.kind == "ass")
            .max_by_key(|(_, t)| t.size)
            .map(|(i, _)| i)
        {
            Some(i) => i,
            None => {
                return (StatusCode::NOT_FOUND, Json(json!({ "error": "没有弹幕文件" }))).into_response();
            }
        },
    };
    let Some(track) = tracks.get(idx) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "字幕轨道不存在" }))).into_response();
    };
    if track.kind != "ass" {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "该轨道不是 ASS 弹幕" }))).into_response();
    }
    let Some(ass) = sub_track_path(&st, &media, &path, idx) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "没有弹幕文件" }))).into_response();
    };
    match read_subtitle(&ass).await {
        Ok(bytes) => (
            StatusCode::OK,
            [
                (header::CONTENT_TYPE, "text/x-ssa; charset=utf-8"),
                (header::CACHE_CONTROL, "private, max-age=3600"),
            ],
            bytes,
        )
            .into_response(),
        Err(_) => (StatusCode::NOT_FOUND, Json(json!({ "error": "没有弹幕文件" }))).into_response(),
    }
}

/// Serves an SRT/VTT subtitle track as WebVTT (browsers only accept VTT in `<track>`).
pub(super) async fn get_sub(
    State(st): State<Arc<AppState>>,
    h: HeaderMap,
    AxPath((id, idx)): AxPath<(i64, usize)>,
) -> Response {
    let user = current_user(&st, &h).await;
    let Some((media, path)) = authorized_ready_media(&st, user.as_ref(), id).await else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "视频不存在" }))).into_response();
    };
    let tracks = subs::parse_subs(&media.subs);
    let Some(track) = tracks.get(idx) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "字幕轨道不存在" }))).into_response();
    };
    if track.kind == "ass" {
        return (StatusCode::BAD_REQUEST, Json(json!({ "error": "该轨道不是 SRT/VTT 字幕" }))).into_response();
    }
    let Some(file) = sub_track_path(&st, &media, &path, idx) else {
        return (StatusCode::NOT_FOUND, Json(json!({ "error": "字幕轨道不存在" }))).into_response();
    };
    match tokio::fs::metadata(&file).await {
        Ok(m) if m.len() > MAX_SUBTITLE_BYTES => {
            return (StatusCode::PAYLOAD_TOO_LARGE, Json(json!({ "error": "字幕文件过大" }))).into_response();
        }
        _ => {}
    }
    let raw = match tokio::fs::read_to_string(&file).await {
        Ok(s) => s,
        Err(_) => return (StatusCode::NOT_FOUND, Json(json!({ "error": "字幕文件不存在" }))).into_response(),
    };
    let vtt = if track.kind == "srt" { subs::srt_to_vtt(&raw) } else { raw };
    (
        StatusCode::OK,
        [
            (header::CONTENT_TYPE, "text/vtt; charset=utf-8"),
            (header::CACHE_CONTROL, "private, max-age=3600"),
        ],
        vtt,
    )
        .into_response()
}

/// Subtitle files are read into memory, so cap their size (a multi-GB .ass would OOM the server).
const MAX_SUBTITLE_BYTES: u64 = 8 * 1024 * 1024;

async fn read_subtitle(path: &StdPath) -> std::io::Result<Vec<u8>> {
    match tokio::fs::metadata(path).await {
        Ok(m) if m.len() > MAX_SUBTITLE_BYTES => {
            return Err(std::io::Error::new(std::io::ErrorKind::InvalidData, "subtitle too large"))
        }
        _ => {}
    }
    tokio::fs::read(path).await
}

/// Streams a file with HTTP Range support.
pub(super) async fn serve_file_range(path: &StdPath, h: &HeaderMap) -> Response {
    let Ok(meta) = tokio::fs::metadata(path).await else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let size = meta.len();
    // Strong validator built from size + mtime: lets browsers keep the file cached and revalidate
    // seeks with a cheap 304 instead of re-downloading megabytes over the LAN.
    let etag = etag_for(&meta);
    if let Some(raw) = h.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok()) {
        if raw.split(',').any(|t| {
            let t = t.trim();
            t == "*" || t == etag || t.strip_prefix("W/") == Some(etag.as_str())
        }) {
            let mut headers = HeaderMap::new();
            headers.insert(header::ETAG, etag.parse().unwrap());
            return (StatusCode::NOT_MODIFIED, headers).into_response();
        }
    }
    if size == 0 {
        let mut headers = HeaderMap::new();
        headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
        headers.insert(header::CONTENT_RANGE, HeaderValue::from_static("bytes */0"));
        return (StatusCode::RANGE_NOT_SATISFIABLE, headers).into_response();
    }
    let ctype = match path.extension().and_then(|e| e.to_str()).map(|s| s.to_ascii_lowercase()) {
        Some(e) if e == "mp4" || e == "m4v" => "video/mp4",
        Some(e) if e == "webm" => "video/webm",
        Some(e) if e == "mov" => "video/quicktime",
        _ => "application/octet-stream",
    };
    let (start, end, status) = match h.get(header::RANGE).and_then(|v| v.to_str().ok()) {
        None => (0, size - 1, StatusCode::OK),
        Some(raw) => match parse_range(raw, size) {
            Ok(Some((s, e))) => (s, e, StatusCode::PARTIAL_CONTENT),
            // Unrecognized syntax or multiple ranges: ignore Range per RFC and return the full 200 response.
            Ok(None) => (0, size - 1, StatusCode::OK),
            Err(()) => {
                let mut headers = HeaderMap::new();
                headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
                headers.insert(
                    header::CONTENT_RANGE,
                    format!("bytes */{size}").parse().unwrap(),
                );
                return (StatusCode::RANGE_NOT_SATISFIABLE, headers).into_response();
            }
        },
    };
    let len = end - start + 1;
    let mut file = match tokio::fs::File::open(path).await {
        Ok(f) => f,
        Err(_) => return StatusCode::NOT_FOUND.into_response(),
    };
    if start > 0 && file.seek(std::io::SeekFrom::Start(start)).await.is_err() {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    }
    let reader = tokio::io::AsyncReadExt::take(file, len);
    let stream = tokio_util::io::ReaderStream::with_capacity(reader, 256 * 1024);
    let mut headers = HeaderMap::new();
    headers.insert(header::ETAG, etag.parse().unwrap());
    headers.insert(header::CONTENT_TYPE, ctype.parse().unwrap());
    headers.insert(header::ACCEPT_RANGES, HeaderValue::from_static("bytes"));
    headers.insert(header::CONTENT_LENGTH, len.to_string().parse().unwrap());
    if status == StatusCode::PARTIAL_CONTENT {
        headers.insert(header::CONTENT_RANGE, format!("bytes {start}-{end}/{size}").parse().unwrap());
    }
    (status, headers, Body::from_stream(stream)).into_response()
}

/// ETag for a media file: size + mtime (second and nanosecond parts) in a quoted string.
fn etag_for(meta: &std::fs::Metadata) -> String {
    use std::time::UNIX_EPOCH;
    let (secs, nanos) = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| (d.as_secs(), d.subsec_nanos()))
        .unwrap_or((0, 0));
    format!("\"{}-{secs}-{nanos}\"", meta.len())
}

/// Parses a single `Range: bytes=...` header.
/// - `Ok(Some((start, end)))`: satisfiable closed interval
/// - `Ok(None)`: unrecognized syntax -> ignore the header and return 200 full content
/// - `Err(())`: valid syntax but unsatisfiable (out of bounds, end < start, zero suffix) -> 416
pub(super) fn parse_range(raw: &str, size: u64) -> Result<Option<(u64, u64)>, ()> {
    let Some(s) = raw.trim().strip_prefix("bytes=") else {
        return Ok(None);
    };
    if s.contains(',') {
        return Ok(None);
    }
    let Some((a, b)) = s.split_once('-') else {
        return Ok(None);
    };
    let a = a.trim();
    let b = b.trim();
    if a.is_empty() {
        // Suffix: bytes=-N -> last N bytes.
        let Ok(n) = b.parse::<u64>() else {
            return Ok(None);
        };
        if n == 0 || size == 0 {
            return Err(());
        }
        let start = size.saturating_sub(n);
        return Ok(Some((start, size - 1)));
    }
    let Ok(start) = a.parse::<u64>() else {
        return Ok(None);
    };
    if start >= size {
        return Err(());
    }
    let end = if b.is_empty() {
        size - 1
    } else {
        let Ok(e) = b.parse::<u64>() else {
            return Ok(None);
        };
        if e < start {
            return Err(());
        }
        e.min(size - 1)
    };
    Ok(Some((start, end)))
}
