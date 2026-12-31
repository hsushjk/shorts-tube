//! Mandatory pre-processing pipeline: scan -> probe -> transcode (if needed) -> cover -> publish.
//!
//! Entries are inserted hidden (pending) and only become visible in the catalogue after the
//! whole pipeline finishes. The pipeline runs either manually (the single "扫描媒体库" button on
//! the admin page) or automatically inside the configured idle window while nobody (signed-in
//! users and anonymous visitors) is using the service.

use crate::db::STATUS_READY;
use crate::state::AppState;
use serde::Serialize;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

/// Minimum interval between two automatic scans while the idle window is active.
pub const AUTO_SCAN_INTERVAL_SECS: i64 = 600;

#[derive(Clone, Debug, Default, Serialize)]
pub struct PipelineProgress {
    pub running: bool,
    pub auto: bool,
    pub run_id: u64,
    /// scan | probe | transcode | cover | done | cancelled | failed
    pub phase: String,
    pub message: String,
    /// i18n key + arguments for `message`; the client prefers these over the Chinese text.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub message_key: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub message_args: Vec<String>,
    pub added: u64,
    pub updated: u64,
    pub removed: u64,
    pub errors: u64,
    pub probed: u64,
    /// Scan phase counters: scanned/total entries across libraries.
    pub scan_done: u64,
    pub scan_total: u64,
    /// Probe phase counters: probed/total files.
    pub probe_done: u64,
    pub probe_total: u64,
    pub transcode_done: u64,
    pub transcode_failed: u64,
    /// Transcode phase counters: transcoded/total files that needed conversion.
    pub transcode_total: u64,
    pub cover_done: u64,
    pub cover_failed: u64,
    /// Cover phase counters: covered/total entries.
    pub cover_total: u64,
    /// Entries still hidden from the catalogue after the last run.
    pub pending_left: u64,
    pub protected: Vec<String>,
}

#[derive(Default)]
pub struct PipelineState {
    progress: Mutex<PipelineProgress>,
    running: AtomicBool,
    cancel: Arc<AtomicBool>,
    next_run: AtomicU64,
    /// Handle of the current run thread. `running` is cleared slightly before the thread returns,
    /// so callers that are about to touch the database must join it instead of polling the flag.
    join: Mutex<Option<std::thread::JoinHandle<()>>>,
}

impl PipelineState {
    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    /// Waits until the current run thread (if any) has fully exited. Returns false on timeout.
    /// Blocking: call from a blocking context, never from the async executor thread directly.
    pub fn wait_stopped(&self, timeout: std::time::Duration) -> bool {
        let handle = {
            let mut slot = self.join.lock().unwrap_or_else(|e| e.into_inner());
            slot.take()
        };
        let Some(handle) = handle else { return true };
        let (tx, rx) = std::sync::mpsc::channel();
        // JoinHandle has no timed join: join on a helper thread and wait with a timeout.
        std::thread::spawn(move || {
            let _ = handle.join();
            let _ = tx.send(());
        });
        rx.recv_timeout(timeout).is_ok()
    }

    /// Poisoning must never cascade into a permanent "running" lock-up: a panic in one worker
    /// leaves the counters intact and the next run overwrites them anyway.
    fn lock_progress(&self) -> std::sync::MutexGuard<'_, PipelineProgress> {
        self.progress.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn snapshot(&self) -> PipelineProgress {
        self.lock_progress().clone()
    }

    pub fn cancel_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.cancel)
    }

    pub fn cancelled(&self) -> bool {
        self.cancel.load(Ordering::SeqCst)
    }

    pub fn progress_lock(&self) -> std::sync::MutexGuard<'_, PipelineProgress> {
        self.lock_progress()
    }

    pub fn update<F: FnOnce(&mut PipelineProgress)>(&self, f: F) {
        let mut p = self.lock_progress();
        f(&mut p);
    }

    /// Like `set_phase`, but also carries the i18n key and its arguments.
    pub fn set_phase_k(&self, phase: &str, key: &str, args: Vec<String>, message: impl Into<String>) {
        self.update(|p| {
            p.phase = phase.to_string();
            p.message = message.into();
            p.message_key = key.to_string();
            p.message_args = args;
        });
    }

    /// Sets only the status line, keeping the phase, with an i18n key.
    pub fn set_message_k(&self, key: &str, args: Vec<String>, message: impl Into<String>) {
        self.update(|p| {
            p.message = message.into();
            p.message_key = key.to_string();
            p.message_args = args;
        });
    }

    fn begin(&self, auto: bool) -> u64 {
        let run_id = self.next_run.fetch_add(1, Ordering::SeqCst) + 1;
        self.cancel.store(false, Ordering::SeqCst);
        self.running.store(true, Ordering::SeqCst);
        let mut p = self.lock_progress();
        *p = PipelineProgress {
            running: true,
            auto,
            run_id,
            phase: "scan".into(),
            message: "开始扫描".into(),
            message_key: "phase.begin".into(),
            message_args: Vec::new(),
            ..Default::default()
        };
        run_id
    }

    fn finish(&self, phase: &str) {
        self.running.store(false, Ordering::SeqCst);
        self.update(|p| {
            p.running = false;
            p.phase = phase.to_string();
        });
    }
}

/// Starts the full pipeline (manual or automatic). Returns false if one is already running.
pub fn spawn(st: Arc<AppState>, auto: bool) -> bool {
    if st.pipeline.running.swap(true, Ordering::SeqCst) {
        return false;
    }
    let ps = Arc::clone(&st.pipeline);
    let run_id = ps.begin(auto);
    st.logs.begin_run();
    if auto {
        st.logs.info_k("log.run.start.auto", vec![run_id.to_string()], format!("开始自动扫描媒体库（run {run_id}）"));
    } else {
        st.logs.info_k("log.run.start.manual", vec![run_id.to_string()], format!("开始手动扫描媒体库（run {run_id}）"));
    }
    let ps_join = Arc::clone(&st.pipeline);
    let handle = std::thread::spawn(move || {
        tracing::info!("预处理流水线开始（{}，run {run_id}）", if auto { "自动" } else { "手动" });
        // A panic must not leave `running` set: that would reject every later scan until restart.
        let res = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run_inner(&st, &ps))) {
            Ok(res) => res,
            Err(payload) => {
                let msg = payload
                    .downcast_ref::<&str>()
                    .map(|s| s.to_string())
                    .or_else(|| payload.downcast_ref::<String>().cloned())
                    .unwrap_or_else(|| "未知 panic".to_string());
                Err(format!("流水线发生 panic：{msg}"))
            }
        };
        if ps.cancelled() {
            ps.set_message_k("phase.cancelled", Vec::new(), "已取消");
            ps.finish("cancelled");
            st.logs.warn_k("log.scan.cancelled", Vec::new(), "扫描已取消");
            return;
        }
        match res {
            Ok(()) => {
                let (msg, args) = {
                    let p = ps.snapshot();
                    let args = vec![
                        p.scan_done.to_string(), p.probe_done.to_string(), p.probe_total.to_string(),
                        p.transcode_done.to_string(), p.transcode_total.to_string(),
                        p.cover_done.to_string(), p.cover_total.to_string(),
                        p.added.to_string(), p.updated.to_string(), p.removed.to_string(),
                    ];
                    (
                        format!(
                            "完成：扫描 {} · 编码 {}/{} · 转码 {}/{} · 封面 {}/{} · 新增 {} · 更新 {} · 移除 {}",
                            p.scan_done, p.probe_done, p.probe_total, p.transcode_done,
                            p.transcode_total, p.cover_done, p.cover_total,
                            p.added, p.updated, p.removed
                        ),
                        args,
                    )
                };
                ps.set_message_k("phase.done", args.clone(), msg.clone());
                ps.finish("done");
                st.logs.info_k("log.pipeline.done", args.clone(), msg.clone());
                st.activity.info_k(
                    "系统",
                    if auto { "act.scan.done.auto" } else { "act.scan.done.manual" },
                    args,
                    msg.clone(),
                );
                tracing::info!("预处理流水线{msg}");
            }
            Err(e) => {
                ps.update(|p| p.errors += 1);
                ps.set_message_k("phase.failed", vec![e.clone()], format!("失败：{e}"));
                ps.finish("failed");
                st.logs.error_k("log.scan.failed", vec![e.clone()], format!("扫描失败：{e}"));
                st.activity.error_k("系统", "act.scan.failed", vec![e.clone()], format!("扫描失败：{e}"));
                tracing::warn!("预处理流水线失败: {e}");
            }
        }
    });
    *ps_join.join.lock().unwrap_or_else(|e| e.into_inner()) = Some(handle);
    true
}

fn run_inner(st: &Arc<AppState>, ps: &Arc<PipelineState>) -> Result<(), String> {
    // Every manual run retries previous failures; automatic runs keep failure markers.
    if !ps.snapshot().auto {
        let _ = st.db.reset_transcode_failures();
        let _ = st.db.reset_probe_failures();
        if let Ok(rd) = std::fs::read_dir(st.data_dir.join("thumbs")) {
            for entry in rd.flatten() {
                if entry.file_name().to_string_lossy().ends_with(".jpg.failed") {
                    let _ = std::fs::remove_file(entry.path());
                }
            }
        }
    }

    // 1+2. Index files and probe container/codec info.
    crate::scan::scan_all(st, ps);
    if ps.cancelled() {
        return Ok(());
    }
    ps.update(|p| p.phase = "transcode".into());

    // 3. Transcode entries browsers cannot play directly.
    let height = st.config().media.transcode_height.clamp(120, 2160);
    let overwrite = st.config().media.transcode_overwrite;
    let rows = st.db.pending_transcode_rows().map_err(|e| e.to_string())?;
    let todo: Vec<_> = rows
        .into_iter()
        .filter(|r| crate::transcode::needs_transcode(&r.rel_path, &r.vcodec, &r.acodec))
        .collect();
    ps.update(|p| {
        p.pending_left = todo.len() as u64;
        p.transcode_total = todo.len() as u64;
        p.transcode_done = 0;
        p.transcode_failed = 0;
    });
    if !todo.is_empty() {
        st.logs.info_k("log.transcode.need", vec![todo.len().to_string()], format!("需要转码 {} 个文件", todo.len()));
        for (i, row) in todo.iter().enumerate() {
            if ps.cancelled() {
                return Ok(());
            }
            let idx = i as u64 + 1;
            ps.set_phase_k("transcode", "phase.transcode", vec![idx.to_string(), row.rel_path.clone()], format!("转码 {} · {}", idx, row.rel_path));
            ps.update(|p| p.transcode_done = idx - 1);
            match crate::transcode::convert_row(st, row, height, overwrite, &ps.cancel_flag()) {
                Ok(()) => {
                    ps.update(|p| p.transcode_done = idx);
                    st.logs.info_k("log.transcode.done", vec![idx.to_string(), todo.len().to_string(), row.rel_path.clone()], format!("转码完成 {idx}/{}：{}", todo.len(), row.rel_path));
                }
                Err(e) => {
                    if ps.cancelled() {
                        return Ok(());
                    }
                    ps.update(|p| {
                        p.transcode_failed += 1;
                        p.errors += 1;
                    });
                    st.logs.warn_k("log.transcode.fail", vec![row.rel_path.clone(), format!("{e}")], format!("转码失败：{}（{e}）", row.rel_path));
                    tracing::warn!("转码失败 (media {}): {e}", row.id);
                    let _ = st.db.set_transcode_failed(row.id, true);
                }
            }
        }
    }
    if ps.cancelled() {
        return Ok(());
    }

    // 4. Generate covers and publish entries that are playable and have a cover.
    cover_stage(st, ps);

    let left = st.db.pending_pipeline_count().unwrap_or(0) as u64;
    ps.update(|p| p.pending_left = left);
    Ok(())
}

fn cover_stage(st: &Arc<AppState>, ps: &Arc<PipelineState>) {
    let rows = match st.db.cover_candidates() {
        Ok(rows) => rows,
        Err(e) => {
            tracing::warn!("读取待抓封面列表失败: {e}");
            return;
        }
    };
    let todo: Vec<_> = rows
        .into_iter()
        // Pending entries still waiting for a transcode are skipped here.
        .filter(|r| r.status == STATUS_READY || !crate::transcode::needs_transcode(&r.rel_path, &r.vcodec, &r.acodec))
        .collect();
    if todo.is_empty() {
        return;
    }
    let total = todo.len();
    let width = st.config().media.thumb_width;
    let workers = st.config().media.thumb_workers.clamp(1, 8);
    ps.update(|p| {
        p.cover_total = total as u64;
        p.cover_done = 0;
        p.cover_failed = 0;
    });
    st.logs.info_k("log.cover.start", vec![total.to_string(), width.to_string(), workers.to_string()], format!("待生成封面 {total} 个（宽度 {width}px · 并发 {workers}）"));
    ps.set_phase_k("cover", "phase.cover", vec![total.to_string()], format!("生成封面并发布（{total} 个）"));
    let queue = Arc::new(Mutex::new(VecDeque::from(todo)));
    let done = Arc::new(AtomicU64::new(0));
    let failed = Arc::new(AtomicU64::new(0));
    let mut handles = Vec::new();
    for _ in 0..workers {
        let st = Arc::clone(st);
        let ps = Arc::clone(ps);
        let queue = Arc::clone(&queue);
        let done = Arc::clone(&done);
        let failed = Arc::clone(&failed);
        handles.push(std::thread::spawn(move || loop {
            if ps.cancelled() {
                return;
            }
            let next = { queue.lock().unwrap().pop_front() };
            let Some(row) = next else { return };
            let Some(root) = st.video_root(&row.library_id) else {
                failed.fetch_add(1, Ordering::Relaxed);
                continue;
            };
            let src = root.join(&row.rel_path);
            let dst = st.thumb_path(row.id);
            let ok = crate::thumbs::make_thumb(&src, &dst, width);
            if ok {
                // Cover + publish is a single UPDATE: a half-done state would hide the video forever.
                match st.db.mark_published(row.id) {
                    Ok(()) => {
                        let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                        ps.update(|p| p.cover_done = n);
                        ps.set_message_k("phase.cover.progress", vec![n.to_string(), total.to_string()], format!("生成封面并发布 {n}/{total}"));
                        st.logs.info_k("log.cover.done", vec![n.to_string(), total.to_string(), row.rel_path.clone()], format!("封面完成 {n}/{total}：{}", row.rel_path));
                    }
                    Err(e) => {
                        failed.fetch_add(1, Ordering::Relaxed);
                        st.logs.warn_k("log.cover.publish_fail", vec![row.rel_path.clone(), format!("{e}")], format!("封面已生成但发布失败：{}（{e}）", row.rel_path));
                        tracing::warn!("发布失败 media {}: {e}", row.id);
                    }
                }
            } else {
                failed.fetch_add(1, Ordering::Relaxed);
                st.logs.warn_k("log.cover.fail", vec![row.rel_path.clone()], format!("封面生成失败（保持隐藏）：{}", row.rel_path));
                tracing::warn!("封面生成失败，保持隐藏: {}", row.rel_path);
            }
        }));
    }
    for h in handles {
        let _ = h.join();
    }
    let f = failed.load(Ordering::Relaxed);
    if f > 0 {
        ps.update(|p| p.cover_failed += f);
    }
}

/// Periodic tick: runs the same pipeline automatically inside the idle window while nobody is
/// online. `last_auto` holds the Unix time of the last automatic run.
pub fn auto_tick(st: &Arc<AppState>, last_auto: &mut i64) {
    if st.pipeline.is_running() {
        return;
    }
    let cfg = st.config();
    if !cfg.media.idle_scan_enabled {
        return;
    }
    if !crate::transcode::in_window(&cfg.media.idle_scan_start, &cfg.media.idle_scan_end) {
        return;
    }
    let now = chrono::Utc::now().timestamp();
    if now - *last_auto < AUTO_SCAN_INTERVAL_SECS {
        return;
    }
    if crate::presence::online_count(st) > 0 {
        return;
    }
    if spawn(Arc::clone(st), true) {
        *last_auto = now;
        tracing::info!("空闲时段且无人在线，自动扫描媒体库");
    }
}

/// While the pipeline runs (manual or automatic), returns a short message so open pages can show
/// the "automation in progress" notice; `None` when idle.
/// Presence notice for anonymous visitors: whether a scan is running, without any message
/// detail (library names and file paths must not leak to callers who signed out or never
/// signed in). Signed-in users get the detail through /api/pipeline.
pub fn busy_message(st: &AppState) -> Option<bool> {
    let p = st.pipeline.snapshot();
    if !p.running {
        return None;
    }
    Some(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_transitions_and_snapshot() {
        let s = PipelineState::default();
        assert!(!s.is_running());
        let id = s.begin(true);
        assert_eq!(id, 1);
        assert!(s.is_running());
        let snap = s.snapshot();
        assert!(snap.running && snap.auto && snap.phase == "scan");
        s.set_phase_k("transcode", "", Vec::new(), "x");
        s.update(|p| p.transcode_done = 3);
        let snap = s.snapshot();
        assert_eq!(snap.phase, "transcode");
        assert_eq!(snap.message, "x");
        assert_eq!(snap.transcode_done, 3);
        s.cancel.store(true, Ordering::SeqCst);
        assert!(s.cancelled());
        s.finish("cancelled");
        assert!(!s.is_running());
        let id2 = s.begin(false);
        assert_eq!(id2, 2);
        assert!(!s.cancelled());
        assert!(!s.snapshot().auto);
    }
}
