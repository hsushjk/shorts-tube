//! Pre-transcoding: converts queued files the browser cannot play into H.264/AAC MP4.
//!
//! Conversion runs as a task in the administrator task queue (immediate or inside an idle time
//! window). A scan routes files into the ready index or the waiting queue; each queued entry is
//! converted and then becomes playable, either by replacing the source or by writing a
//! `*.transcoded.mp4` copy next to it and keeping the original out of the catalogue.

use crate::db::VideoRow;
use crate::state::AppState;
use std::sync::atomic::AtomicBool;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// Hard limit for one ffmpeg conversion. A stuck decoder must not keep the pipeline running
/// indefinitely, which would block every later scan.
const MAX_TRANSCODE_SECS: u64 = 4 * 60 * 60;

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
pub fn needs_transcode(rel_path: &str, vcodec: &str, acodec: &str) -> bool {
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

/// Converts one hidden entry into an H.264/AAC MP4 and updates its index row.
/// The row stays hidden (pending) until the cover stage publishes it.
/// Writes a `.failed` marker next to the output on failure so automatic runs do not retry it.
pub fn convert_row(
    st: &AppState,
    row: &VideoRow,
    height: u32,
    overwrite: bool,
    cancel: &AtomicBool,
) -> anyhow::Result<()> {
    let Some(root) = st.video_root(&row.library_id) else {
        anyhow::bail!("媒体库不存在");
    };
    let src = root.join(&row.rel_path);
    if !src.exists() {
        anyhow::bail!("源文件不存在: {}", src.display());
    }
    let direct = is_direct_ext(&ext_of(&row.rel_path));

    // Output path and the final relative path stored in the index.
    let (out, final_rel): (PathBuf, String) = if overwrite {
        if direct {
            let tmp = src.with_file_name(format!(".tmp-{}-{}.mp4", row.id, std::process::id()));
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
        let mut cand = transcoded_sibling(&src);
        if cand.exists() {
            // Another video with the same stem (or a previous run) owns that name: do not overwrite
            // it; fall back to an id-unique sibling instead.
            let stem = src.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            cand = src.with_file_name(format!("{stem}.transcoded-{}.mp4", row.id));
        }
        if cand.exists() {
            anyhow::bail!("转码目标已存在: {}", cand.display());
        }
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
    if !run_transcode(cancel, &src, &out, height) {
        let _ = std::fs::remove_file(&out);
        if cancel.load(Ordering::SeqCst) {
            anyhow::bail!("已取消");
        }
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
    let mtime_ms = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or_else(|| chrono::Utc::now().timestamp_millis());
    let (folder, file_name) = split_rel(&final_rel);

    if overwrite {
        // Keep the original untouched until the index row is committed: a database failure or a
        // crash in between must not destroy the only copy of a video.
        let backup = backup_path(&src, row.id);
        std::fs::rename(&src, &backup)?;
        let committed = (|| -> anyhow::Result<()> {
            if direct {
                std::fs::rename(&out, &src)?;
            }
            st.db.finish_transcode(
                row.id,
                &final_rel,
                &folder,
                &file_name,
                size,
                mtime,
                width,
                height_out,
            )?;
            Ok(())
        })();
        match committed {
            Ok(()) => {
                let _ = std::fs::remove_file(&backup);
            }
            Err(e) => {
                if direct {
                    let _ = std::fs::remove_file(&src);
                }
                // Restore the original; if the rename also fails the source survives only as the
                // .bak-*.orig copy, so log an error instead of losing the file silently.
                if std::fs::rename(&backup, &src).is_err() && backup.exists() {
                    tracing::error!("回滚失败：原片仅剩备份 {}（转码错误: {e}）", backup.display());
                }
                let _ = std::fs::remove_file(&out);
                return Err(e);
            }
        }
    } else {
        // Keep the original on disk but out of the catalogue; the copy becomes the entry that
        // will be published after its cover is generated.
        st.db.set_status(row.id, crate::db::STATUS_RETIRED)?;
        let new_id = st.db.upsert_media(
            &row.library_id,
            &final_rel,
            &folder,
            &file_name,
            size,
            mtime,
            mtime_ms,
            row.has_ass,
            &row.subs,
        )?;
        st.db.finish_transcode(new_id, &final_rel, &folder, &file_name, size, mtime, width, height_out)?;
        let _ = std::fs::remove_file(st.thumb_path(new_id));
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

/// Hidden backup next to the source (renames stay on the same filesystem); the leading dot keeps
/// the scan from indexing it while a run is in flight.
fn backup_path(src: &Path, id: i64) -> PathBuf {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    src.with_file_name(format!(".bak-{id}-{}-{n}.orig", std::process::id()))
}

fn split_rel(rel: &str) -> (String, String) {
    match rel.rsplit_once('/') {
        Some((dir, name)) => (dir.to_string(), name.to_string()),
        None => (String::new(), rel.to_string()),
    }
}

fn run_transcode(cancel: &AtomicBool, src: &Path, dst: &Path, height: u32) -> bool {
    static SEQ: AtomicU64 = AtomicU64::new(0);
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = dst.with_file_name(format!(".tmp-{}-{n}.mp4", std::process::id()));
    // min(height, ih): do not upscale low-resolution sources; commas inside expressions must be escaped.
    let vf = format!("scale=-2:min({height}\\,ih)");
    let mut ok = run_ffmpeg(cancel, src, &tmp, &vf);
    if !ok {
        let _ = std::fs::remove_file(&tmp);
        if cancel.load(Ordering::SeqCst) {
            return false;
        }
        ok = run_ffmpeg(cancel, src, &tmp, &format!("scale=-2:{height}"));
    }
    if ok && tmp.exists() && std::fs::rename(&tmp, dst).is_ok() {
        return true;
    }
    let _ = std::fs::remove_file(&tmp);
    false
}

fn kill_child(child: &mut std::process::Child) {
    let _ = child.kill();
    let _ = child.wait();
}

fn run_ffmpeg(cancel: &AtomicBool, src: &Path, out: &Path, vf: &str) -> bool {
    let mut cmd = std::process::Command::new("ffmpeg");
    cmd.args(["-y", "-loglevel", "error", "-i"]);
    cmd.arg(src);
    cmd.args([
        "-map", "0:v:0", "-map", "0:a:0?", "-sn", "-vf", vf, "-c:v", "libx264", "-preset",
        "veryfast", "-crf", "26", "-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "128k",
        "-movflags", "+faststart",
    ]);
    cmd.arg(out);
    cmd.stdout(std::process::Stdio::null());
    // stderr must not be a pipe nobody drains: a chatty ffmpeg would block on a full pipe and the
    // parent would wait indefinitely.
    cmd.stderr(std::process::Stdio::null());
    cmd.stdin(std::process::Stdio::null());
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            tracing::warn!("无法启动 ffmpeg: {e}");
            return false;
        }
    };
    let started = std::time::Instant::now();
    loop {
        if cancel.load(Ordering::SeqCst) {
            kill_child(&mut child);
            return false;
        }
        if started.elapsed() > Duration::from_secs(MAX_TRANSCODE_SECS) {
            kill_child(&mut child);
            tracing::warn!("ffmpeg 超过 {} 秒，已终止", MAX_TRANSCODE_SECS);
            return false;
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                return status.success() && out.exists();
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(250)),
            Err(e) => {
                tracing::warn!("等待 ffmpeg 失败: {e}");
                return false;
            }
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

    #[test]
    fn transcode_decision_uses_container_and_codecs() {
        assert!(!needs_transcode("a.mp4", "h264", "aac"));
        assert!(needs_transcode("b.mkv", "h264", "aac"));
        assert!(needs_transcode("c.mp4", "hevc", "aac"));
        assert!(needs_transcode("d.mp4", "h264", "ac3"));
        // Not probed yet: container check only.
        assert!(!needs_transcode("e.mp4", "", ""));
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
