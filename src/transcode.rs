//! Background pre-transcoding.
//!
//! The index is split in two parts: playable files and files waiting for conversion. A manual scan
//! probes every file and routes what the browser cannot play into the waiting queue; this worker
//! converts queued files either immediately or only inside an administrator-defined idle window.
//! When a conversion finishes the entry becomes playable and leaves the queue.
//!
//! Conversion either replaces the original file or writes a `*.transcoded.mp4` copy next to it,
//! keeping the original but hiding it from the catalogue.

use crate::config::Config;
use crate::db::{VideoRow, STATUS_READY, STATUS_RETIRED};
use crate::state::AppState;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

/// Containers that `<video>` can play directly.
pub fn is_direct_ext(ext: &str) -> bool {
    matches!(ext.to_ascii_lowercase().as_str(), "mp4" | "m4v" | "webm" | "mov")
}

pub fn ext_of(rel_path: &str) -> String {
    rel_path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
}

fn is_direct_vcodec(codec: &str) -> bool {
    matches!(codec.to_ascii_lowercase().as_str(), "h264" | "vp8" | "vp9" | "av1" | "theora")
}

fn is_direct_acodec(codec: &str) -> bool {
    matches!(
        codec.to_ascii_lowercase().as_str(),
        "aac" | "mp3" | "opus" | "vorbis" | "flac"
    )
}

/// Decides whether the file must be converted: the container is not browser-friendly, or the probed
/// video/audio codec is outside the direct-play whitelist. Files that have not been probed yet fall
/// back to the container check only.
pub fn needs_transcode(cfg: &Config, rel_path: &str, vcodec: &str, acodec: &str) -> bool {
    if !cfg.media.transcode {
        return false;
    }
    if !is_direct_ext(&ext_of(rel_path)) {
        return true;
    }
    if !vcodec.is_empty() && !is_direct_vcodec(vcodec) {
        return true;
    }
    if !acodec.is_empty() && !is_direct_acodec(acodec) {
        return true;
    }
    false
}

/// Output path of a non-destructive conversion: `<stem>.transcoded.mp4` next to the source.
pub fn transcoded_sibling(src: &Path) -> PathBuf {
    let stem = src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    src.with_file_name(format!("{stem}.transcoded.mp4"))
}

pub fn failed_marker(dst: &Path) -> PathBuf {
    let mut s = dst.as_os_str().to_os_string();
    s.push(".failed");
    PathBuf::from(s)
}

/// Parses `HH:MM` into minutes after midnight.
fn parse_hhmm(s: &str) -> Option<u32> {
    let (h, m) = s.trim().split_once(':')?;
    let h: u32 = h.parse().ok()?;
    let m: u32 = m.parse().ok()?;
    if h > 23 || m > 59 {
        return None;
    }
    Some(h * 60 + m)
}

/// Whether `s` is a valid `HH:MM` time of day.
pub fn valid_hhmm(s: &str) -> bool {
    parse_hhmm(s).is_some()
}

/// Whether the current local time lies inside the idle window. Identical endpoints mean "all day";
/// a window whose start is later than its end wraps over midnight.
pub fn in_window(start: &str, end: &str) -> bool {
    let (Some(a), Some(b)) = (parse_hhmm(start), parse_hhmm(end)) else {
        return false;
    };
    let now = chrono::Local::now().time();
    let cur = now.format("%H").to_string().parse::<u32>().unwrap_or(0) * 60
        + now.format("%M").to_string().parse::<u32>().unwrap_or(0);
    in_window_minutes(cur, a, b)
}

fn in_window_minutes(cur: u32, a: u32, b: u32) -> bool {
    if a == b {
        return true;
    }
    if a < b {
        cur >= a && cur < b
    } else {
        cur >= a || cur < b
    }
}

/// Stops the worker between files and kills a conversion that is currently running.
pub fn pause(st: &Arc<AppState>) {
    st.transcode_paused.store(true, Ordering::SeqCst);
    if let Ok(slot) = st.transcode_child.lock() {
        if let Some(pid) = *slot {
            let _ = std::process::Command::new("kill").arg("-TERM").arg(pid.to_string()).output();
        }
    }
}

pub fn resume(st: &Arc<AppState>) {
    st.transcode_paused.store(false, Ordering::SeqCst);
}

/// Starts the background conversion worker (one conversion at a time, leaving CPU for playback).
pub fn spawn_worker(st: Arc<AppState>) {
    std::thread::spawn(move || loop {
        if st.transcode_paused.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_secs(2));
            continue;
        }
        let cfg = st.config();
        if !cfg.media.transcode {
            std::thread::sleep(Duration::from_secs(10));
            continue;
        }
        if cfg.media.transcode_mode == "idle"
            && !in_window(&cfg.media.transcode_start, &cfg.media.transcode_end)
        {
            std::thread::sleep(Duration::from_secs(30));
            continue;
        }
        match st.db.pending_transcode(1) {
            Ok(rows) => match rows.into_iter().next() {
                Some(row) => {
                    if st.transcode_paused.load(Ordering::SeqCst) {
                        continue;
                    }
                    if let Err(e) = convert_one(&st, &cfg, &row) {
                        tracing::warn!("转码失败 (media {}): {e}", row.id);
                        let _ = st.db.set_transcode_failed(row.id, true);
                    }
                }
                None => std::thread::sleep(Duration::from_secs(5)),
            },
            Err(e) => {
                tracing::error!("读取待转码队列失败: {e}");
                std::thread::sleep(Duration::from_secs(10));
            }
        }
    });
}

fn convert_one(st: &Arc<AppState>, cfg: &Config, row: &VideoRow) -> anyhow::Result<()> {
    let Some(root) = st.video_root(&row.library_id) else {
        anyhow::bail!("媒体库不存在");
    };
    let src = root.join(&row.rel_path);
    if !src.exists() {
        anyhow::bail!("源文件不存在: {}", src.display());
    }
    let height = cfg.media.transcode_height.clamp(120, 2160);
    let overwrite = cfg.media.transcode_overwrite;
    let direct = is_direct_ext(&ext_of(&row.rel_path));

    // Output path and the final relative path stored in the index.
    let (out, final_rel): (PathBuf, String) = if overwrite {
        if direct {
            let tmp = src.with_file_name(format!(
                ".tmp-{}-{}.mp4",
                row.id,
                std::process::id()
            ));
            (tmp, row.rel_path.clone())
        } else {
            let stem = src
                .file_stem()
                .map(|s| s.to_string_lossy().to_string())
                .unwrap_or_default();
            let candidate = src.with_file_name(format!("{stem}.mp4"));
            if candidate.exists() && candidate != src {
                anyhow::bail!("目标文件已存在: {}", candidate.display());
            }
            let rel = sibling_rel(&row.rel_path, &format!("{stem}.mp4"));
            (candidate, rel)
        }
    } else {
        let cand = transcoded_sibling(&src);
        let name = cand
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| format!("{}.mp4", row.id));
        let rel = sibling_rel(&row.rel_path, &name);
        (cand, rel)
    };

    if let Some(parent) = out.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let marker = failed_marker(&out);
    let _ = std::fs::remove_file(&marker);
    if !run_transcode(st, &src, &out, height) {
        let _ = std::fs::write(&marker, b"1");
        anyhow::bail!("ffmpeg 返回失败");
    }

    let (width, height_out) = probe_dims(&out).unwrap_or((0, 0));
    let meta = std::fs::metadata(&out)?;
    let size = meta.len() as i64;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or_else(|| chrono::Utc::now().timestamp());
    let (folder, file_name) = split_rel(&final_rel);

    if overwrite {
        if !direct {
            // The converted copy replaces the source.
            let _ = std::fs::remove_file(&src);
        } else {
            std::fs::rename(&out, &src)?;
        }
        st.db
            .finish_transcode(row.id, &final_rel, &folder, &file_name, size, mtime, width, height_out)?;
        let _ = std::fs::remove_file(st.thumb_path(row.id));
    } else {
        // Keep the original on disk but out of the catalogue; the copy becomes a normal entry.
        st.db.set_status(row.id, STATUS_RETIRED)?;
        let new_id = st.db.upsert_media(
            &row.library_id,
            &final_rel,
            &folder,
            &file_name,
            size,
            mtime,
            false,
            "[]",
        )?;
        st.db.set_probe(new_id, "h264", "aac", width, height_out)?;
        st.db.set_status(new_id, STATUS_READY)?;
        let _ = st.db.unmark_missing(new_id);
        let _ = std::fs::remove_file(st.thumb_path(new_id));
        let _ = st.db.reset_thumb(new_id);
    }
    tracing::info!("转码完成 media {} -> {}", row.id, final_rel);
    Ok(())
}

fn sibling_rel(rel_path: &str, file_name: &str) -> String {
    match rel_path.rsplit_once('/') {
        Some((dir, _)) => format!("{dir}/{file_name}"),
        None => file_name.to_string(),
    }
}

fn split_rel(rel: &str) -> (String, String) {
    match rel.rsplit_once('/') {
        Some((dir, name)) => (dir.to_string(), name.to_string()),
        None => (String::new(), rel.to_string()),
    }
}

fn run_transcode(st: &Arc<AppState>, src: &Path, dst: &Path, height: u32) -> bool {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = dst.with_file_name(format!(".tmp-{}-{n}.mp4", std::process::id()));
    // min(height, ih): do not upscale low-resolution sources; commas inside expressions must be escaped.
    let vf = format!("scale=-2:min({height}\\,ih)");
    let mut ok = run_ffmpeg(st, src, &tmp, &vf);
    if !ok {
        let _ = std::fs::remove_file(&tmp);
        if st.transcode_paused.load(Ordering::SeqCst) {
            return false;
        }
        ok = run_ffmpeg(st, src, &tmp, &format!("scale=-2:{height}"));
    }
    if ok && tmp.exists() && std::fs::rename(&tmp, dst).is_ok() {
        return true;
    }
    let _ = std::fs::remove_file(&tmp);
    false
}

fn run_ffmpeg(st: &Arc<AppState>, src: &Path, out: &Path, vf: &str) -> bool {
    let mut cmd = std::process::Command::new("ffmpeg");
    cmd.args(["-y", "-loglevel", "error", "-i"]);
    cmd.arg(src);
    cmd.args([
        "-map", "0:v:0", "-map", "0:a:0?", "-sn", "-vf", vf, "-c:v", "libx264", "-preset",
        "veryfast", "-crf", "26", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "128k",
        "-movflags", "+faststart",
    ]);
    cmd.arg(out);
    let child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!("无法启动 ffmpeg: {e}");
            return false;
        }
    };
    let pid = child.id();
    if let Ok(mut slot) = st.transcode_child.lock() {
        *slot = Some(pid);
    }
    let status = child.wait_with_output();
    if let Ok(mut slot) = st.transcode_child.lock() {
        *slot = None;
    }
    match status {
        Ok(outp) => outp.status.success() && out.exists(),
        Err(e) => {
            tracing::warn!("等待 ffmpeg 失败: {e}");
            false
        }
    }
}

fn probe_dims(path: &Path) -> Option<(i64, i64)> {
    let out = std::process::Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height",
            "-of",
            "csv=p=0",
        ])
        .arg(path)
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let mut parts = text.trim().split(',');
    let w = parts.next()?.trim().parse().ok()?;
    let h = parts.next()?.trim().parse().ok()?;
    Some((w, h))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(transcode: bool) -> Config {
        let mut cfg = Config::default();
        cfg.media.transcode = transcode;
        cfg
    }

    #[test]
    fn transcode_decision_uses_container_and_codecs() {
        let c = cfg(true);
        assert!(!needs_transcode(&c, "a.mp4", "h264", "aac"));
        assert!(needs_transcode(&c, "b.mkv", "h264", "aac"));
        assert!(needs_transcode(&c, "c.mp4", "hevc", "aac"));
        assert!(needs_transcode(&c, "d.mp4", "h264", "ac3"));
        // Not probed yet: container check only.
        assert!(!needs_transcode(&c, "e.mp4", "", ""));
        let off = cfg(false);
        assert!(!needs_transcode(&off, "f.mkv", "hevc", "ac3"));
    }

    #[test]
    fn idle_window_handles_wrapping_and_invalid_values() {
        assert!(in_window_minutes(120, 60, 300));
        assert!(!in_window_minutes(30, 60, 300));
        // 23:00 - 02:00 wraps over midnight.
        assert!(in_window_minutes(1380, 1320, 120));
        assert!(in_window_minutes(60, 1320, 120));
        assert!(!in_window_minutes(600, 1320, 120));
        assert!(in_window_minutes(0, 0, 0));
        assert!(!in_window("bad", "06:00"));
    }

    #[test]
    fn transcoded_sibling_keeps_directory() {
        assert_eq!(
            transcoded_sibling(Path::new("/videos/a/b.mkv")),
            PathBuf::from("/videos/a/b.transcoded.mp4")
        );
    }
}
