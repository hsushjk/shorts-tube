//! Thumbnail generation via ffmpeg frame extraction, run by background worker threads.

use crate::state::AppState;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// Failure marker file: `data/thumbs/<id>.jpg.failed`.
/// After a failed extraction (for example, a file with broken color metadata), ffmpeg is not retried on every request.
pub fn failed_marker(dst: &Path) -> PathBuf {
    let mut s = dst.as_os_str().to_os_string();
    s.push(".failed");
    PathBuf::from(s)
}

/// Generates thumbnails for all entries with thumb_ready = 0 (background call).
///
/// `thumb_workers` range 0..=8: 0 disables background warm-up and generates every cover on demand.
pub fn spawn_thumb_workers(st: Arc<AppState>) {
    let cfg = st.config();
    let workers = cfg.media.thumb_workers.min(8);
    let width = cfg.media.thumb_width;
    for _ in 0..workers {
        let st = Arc::clone(&st);
        std::thread::spawn(move || loop {
            let libs: Vec<String> = st.config().libraries.iter().map(|l| l.id.clone()).collect();
            let mut did_work = false;
            for lib in libs {
                let Ok(pending) = st.db.pending_thumbs(&lib, 1) else { continue };
                let Some((id, rel)) = pending.into_iter().next() else { continue };
                // On-demand extraction is already running for this entry; try again later.
                if !claim_thumb(&st, id) {
                    std::thread::sleep(std::time::Duration::from_millis(200));
                    continue;
                }
                did_work = true;
                if let Some(root) = st.video_root(&lib) {
                    let src = root.join(&rel);
                    let dst = st.thumb_path(id);
                    // Mark thumb_ready on both success and failure to avoid endless retries;
                    // on failure make_thumb has written the .failed marker, so poster requests will
                    // not invoke ffmpeg again.
                    let _ok = make_thumb(&src, &dst, width);
                    let _ = st.db.set_thumb_ready(id);
                }
                release_thumb(&st, id);
            }
            if !did_work {
                std::thread::sleep(std::time::Duration::from_secs(3));
            }
        });
    }
}

/// Claims the right to generate a thumbnail for an id (prevents duplicate ffmpeg work between
/// workers and on-demand requests).
pub fn claim_thumb(st: &AppState, id: i64) -> bool {
    st.thumb_inflight.lock().unwrap().insert(id)
}

pub fn release_thumb(st: &AppState, id: i64) {
    st.thumb_inflight.lock().unwrap().remove(&id);
}

/// Generates a thumbnail. Returns true on success; on failure writes a `.failed` marker and returns false.
pub fn make_thumb(src: &Path, dst: &Path, width: u32) -> bool {
    if dst.exists() {
        let _ = std::fs::remove_file(failed_marker(dst));
        return true;
    }
    let marker = failed_marker(dst);
    if marker.exists() {
        return false;
    }
    if let Some(parent) = dst.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    // Write to a temporary file and rename: prevents partial JPEGs from being served and concurrent writes.
    static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
    let n = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = dst.with_file_name(format!("tmp-{}-{n}.jpg", std::process::id()));
    let scale = format!("scale={}:-2", width);

    let mut ok = run_ffmpeg(src, &tmp, &scale, true);
    if !ok {
        // Short clips may end before 1 second; fall back to the first frame.
        let _ = std::fs::remove_file(&tmp);
        ok = run_ffmpeg(src, &tmp, &scale, false);
    }
    if ok && tmp.exists() && std::fs::rename(&tmp, dst).is_ok() {
        let _ = std::fs::remove_file(&marker);
        return true;
    }
    let _ = std::fs::remove_file(&tmp);
    if std::fs::write(&marker, b"1").is_err() {
        tracing::warn!("无法写入缩略图失败标记: {}", marker.display());
    }
    false
}

fn run_ffmpeg(src: &Path, out: &Path, scale: &str, seek: bool) -> bool {
    let mut cmd = std::process::Command::new("ffmpeg");
    cmd.arg("-y").args(["-loglevel", "error"]);
    if seek {
        cmd.args(["-ss", "00:00:01"]);
    }
    cmd.args([
        "-i",
        &src.to_string_lossy(),
        "-frames:v",
        "1",
        "-vf",
        scale,
        "-q:v",
        "4",
        &out.to_string_lossy(),
    ]);
    cmd.status().map(|s| s.success() && out.exists()).unwrap_or(false)
}
