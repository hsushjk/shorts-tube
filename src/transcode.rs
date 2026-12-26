//! Optional on-demand transcoding: containers or codecs that browsers cannot play directly are converted
//!
//! - Disabled by default; enable with `[media] transcode = true` and add mkv/avi/flv/ts etc. to `extensions`.
//! - Transcoding runs once on first playback in a background thread; later requests stream the cached file with Range.
//! - Failures write a `.failed` marker and are not retried automatically (use POST /api/transcode/retry/{id}).

use crate::config::Config;
use crate::db::VideoRow;
use crate::state::AppState;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// Containers that `<video>` can play directly (served as-is, no transcoding).
pub fn is_direct_ext(ext: &str) -> bool {
    matches!(ext.to_ascii_lowercase().as_str(), "mp4" | "m4v" | "webm" | "mov")
}

pub fn ext_of(rel_path: &str) -> String {
    rel_path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
}

/// Codecs that browsers can play directly inside a supported container.
fn is_direct_vcodec(codec: &str) -> bool {
    matches!(codec.to_ascii_lowercase().as_str(), "h264" | "vp8" | "vp9" | "av1" | "theora")
}

fn is_direct_acodec(codec: &str) -> bool {
    matches!(
        codec.to_ascii_lowercase().as_str(),
        "aac" | "mp3" | "opus" | "vorbis" | "flac"
    )
}

/// Decides whether the file must be transcoded: either the container is not browser-friendly,
/// or the probed video/audio codec is outside the direct-play whitelist.
/// Files that have not been probed yet fall back to the container check only.
pub fn needs_transcode(cfg: &Config, v: &VideoRow) -> bool {
    if !cfg.media.transcode {
        return false;
    }
    if !is_direct_ext(&ext_of(&v.rel_path)) {
        return true;
    }
    if !v.vcodec.is_empty() && !is_direct_vcodec(&v.vcodec) {
        return true;
    }
    if !v.acodec.is_empty() && !is_direct_acodec(&v.acodec) {
        return true;
    }
    false
}

pub fn cache_path_in(data_dir: &Path, id: i64) -> PathBuf {
    data_dir.join("transcode").join(format!("{id}.mp4"))
}

pub fn cache_path(st: &AppState, id: i64) -> PathBuf {
    cache_path_in(&st.data_dir, id)
}

pub fn failed_marker(dst: &Path) -> PathBuf {
    let mut s = dst.as_os_str().to_os_string();
    s.push(".failed");
    PathBuf::from(s)
}

/// Starts a background transcode (at most one per id). Returns whether a new job was started.
pub fn start(st: &Arc<AppState>, id: i64, src: PathBuf) -> bool {
    let dst = cache_path(st, id);
    if dst.exists() {
        return false;
    }
    let height = st.config().media.transcode_height.clamp(120, 2160);
    {
        let Ok(mut map) = st.transcode.lock() else { return false };
        let now = chrono::Utc::now().timestamp();
        // Clear stale entries in case a worker exited unexpectedly and left an id stuck as transcoding.
        map.retain(|_, t| now - *t <= 6 * 3600);
        if map.contains_key(&id) {
            return false;
        }
        // At most 8 concurrent transcode jobs.
        if map.len() >= 8 {
            return false;
        }
        map.insert(id, now);
    }
    let st2 = Arc::clone(st);
    std::thread::spawn(move || {
        let ok = run_transcode(&src, &dst, height);
        if let Ok(mut map) = st2.transcode.lock() {
            map.remove(&id);
        }
        if ok {
            tracing::info!("转码完成: {}", dst.display());
        } else {
            tracing::warn!("转码失败: {}", src.display());
        }
    });
    true
}

fn run_transcode(src: &Path, dst: &Path, height: u32) -> bool {
    if dst.exists() {
        return true;
    }
    let marker = failed_marker(dst);
    if marker.exists() {
        return false;
    }
    if let Some(parent) = dst.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = dst.with_file_name(format!("tmp-{}-{n}.mp4", std::process::id()));
    // min(height, ih): do not upscale low-resolution sources; commas inside expressions must be escaped.
    let vf = format!("scale=-2:min({height}\\,ih)");
    let mut ok = run_ffmpeg(src, &tmp, &vf);
    if !ok {
        let _ = std::fs::remove_file(&tmp);
        ok = run_ffmpeg(src, &tmp, &format!("scale=-2:{height}"));
    }
    if ok && tmp.exists() && std::fs::rename(&tmp, dst).is_ok() {
        let _ = std::fs::remove_file(&marker);
        return true;
    }
    let _ = std::fs::remove_file(&tmp);
    if std::fs::write(&marker, b"1").is_err() {
        tracing::warn!("无法写入转码失败标记: {}", marker.display());
    }
    false
}

fn run_ffmpeg(src: &Path, out: &Path, vf: &str) -> bool {
    let mut cmd = std::process::Command::new("ffmpeg");
    cmd.args(["-y", "-loglevel", "error", "-i"]);
    cmd.arg(src);
    cmd.args([
        "-map",
        "0:v:0",
        "-map",
        "0:a:0?",
        "-sn",
        "-vf",
        vf,
        "-c:v",
        "libx264",
        "-preset",
        "veryfast",
        "-crf",
        "26",
        "-pix_fmt",
        "yuv420p",
        "-c:a",
        "aac",
        "-b:a",
        "128k",
        "-movflags",
        "+faststart",
    ]);
    cmd.arg(out);
    cmd.status().map(|s| s.success() && out.exists()).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;

    fn row(rel: &str, vcodec: &str, acodec: &str) -> VideoRow {
        VideoRow {
            id: 1,
            library_id: "lib".into(),
            rel_path: rel.into(),
            folder: String::new(),
            file_name: rel.rsplit('/').next().unwrap_or(rel).into(),
            size: 1,
            mtime: 1,
            has_ass: false,
            thumb_ready: false,
            subs: "[]".into(),
            vcodec: vcodec.into(),
            acodec: acodec.into(),
            width: 1280,
            height: 720,
        }
    }

    #[test]
    fn transcode_decision_uses_container_and_codecs() {
        let mut cfg = Config::default();
        cfg.media.transcode = true;
        assert!(!needs_transcode(&cfg, &row("a.mp4", "h264", "aac")));
        assert!(needs_transcode(&cfg, &row("b.mkv", "h264", "aac")));
        assert!(needs_transcode(&cfg, &row("c.mp4", "hevc", "aac")));
        assert!(needs_transcode(&cfg, &row("d.mp4", "h264", "ac3")));
        // Not probed yet: container check only.
        assert!(!needs_transcode(&cfg, &row("e.mp4", "", "")));
        cfg.media.transcode = false;
        assert!(!needs_transcode(&cfg, &row("f.mkv", "hevc", "ac3")));
    }
}
