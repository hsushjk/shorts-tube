//! Logs for the admin page: pipeline logs and the activity feed.
//!
//! Records always live in bounded in-memory ring buffers (default 500 per buffer, oldest
//! dropped first). Writing them to disk is opt-in (`[logging] enabled = true`): when enabled,
//! every record is also appended as one JSON line to `<data_dir>/<logging.dir>/pipeline.log`
//! or `activity.log` by a dedicated writer thread, rotating at `max_file_bytes` and keeping
//! at most `max_files` files per kind. When disabled (the default) nothing is written to disk.
//! Disk errors never block or fail request handling: lines are dropped and counted.

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{sync_channel, SyncSender, TrySendError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

/// Default capacity of each in-memory buffer.
pub const DEFAULT_LOG_LIMIT: usize = 500;

pub const LEVEL_INFO: &str = "info";
pub const LEVEL_WARN: &str = "warn";
pub const LEVEL_ERROR: &str = "error";

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct LogEntry {
    pub ts: String,
    pub level: String,
    pub msg: String,
    /// i18n key for the message ("scan.done"); empty for free-form text.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key: String,
    /// Positional arguments for `key` ({0}, {1}, ...).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ActivityEntry {
    pub ts: String,
    pub level: String,
    pub who: String,
    pub msg: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub key: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
}

/// A log message carried as (i18n key + arguments) with the server-side Chinese text as the
/// fallback for the `zh` locale and for stdout/tests.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Msg {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub key: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    pub msg: String,
}

impl Msg {
    pub fn keyed(key: &str, args: Vec<String>, text: impl Into<String>) -> Self {
        Self { key: key.to_string(), args, msg: text.into() }
    }
}

pub struct LogBuffer<T> {
    inner: Mutex<VecDeque<T>>,
    limit: Mutex<usize>,
}

impl<T> Default for LogBuffer<T> {
    fn default() -> Self {
        Self::with_limit(DEFAULT_LOG_LIMIT)
    }
}

impl<T> LogBuffer<T> {
    pub fn with_limit(limit: usize) -> Self {
        let cap = if limit == 0 { DEFAULT_LOG_LIMIT } else { limit };
        Self {
            inner: Mutex::new(VecDeque::with_capacity(cap.min(4096))),
            limit: Mutex::new(cap),
        }
    }

    pub fn limit(&self) -> usize {
        *self.limit.lock().unwrap()
    }

    pub fn set_limit(&self, limit: usize) {
        let cap = if limit == 0 { DEFAULT_LOG_LIMIT } else { limit };
        let mut lim = self.limit.lock().unwrap();
        *lim = cap;
        let mut q = self.inner.lock().unwrap();
        while q.len() > cap {
            q.pop_front();
        }
    }

    pub fn push(&self, item: T) {
        let cap = *self.limit.lock().unwrap();
        let mut q = self.inner.lock().unwrap();
        q.push_back(item);
        while q.len() > cap {
            q.pop_front();
        }
    }

    pub fn clear(&self) {
        self.inner.lock().unwrap().clear();
    }

    pub fn len(&self) -> usize {
        self.inner.lock().unwrap().len()
    }
}

impl<T: Clone> LogBuffer<T> {
    pub fn snapshot(&self) -> Vec<T> {
        self.inner.lock().unwrap().iter().cloned().collect()
    }
}

/// Disk settings for the optional log files. `dir` is relative to `<data_dir>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileLogOptions {
    pub enabled: bool,
    pub dir: PathBuf,
    pub max_file_bytes: u64,
    pub max_files: usize,
}

impl Default for FileLogOptions {
    fn default() -> Self {
        Self { enabled: false, dir: PathBuf::from("logs"), max_file_bytes: 2 * 1024 * 1024, max_files: 5 }
    }
}

const LOG_KINDS: [&str; 2] = ["pipeline", "activity"];
const LOG_QUEUE: usize = 1024;

enum FileCmd {
    Line(&'static str, String),
    Reconfigure(FileLogOptions),
    /// Acknowledge once every line queued before this command has been written.
    Flush(std::sync::mpsc::Sender<()>),
    /// Truncate both log files on disk (admin "clear" buttons) and acknowledge.
    Truncate(&'static str, std::sync::mpsc::Sender<()>),
}

struct WriterFile {
    file: File,
    bytes: u64,
}

struct Writer {
    base: PathBuf,
    opts: FileLogOptions,
    files: [Option<WriterFile>; 2],
}

impl Writer {
    fn open(&mut self, idx: usize) -> std::io::Result<()> {
        let dir = self.base.join(&self.opts.dir);
        std::fs::create_dir_all(&dir)?;
        let path = dir.join(format!("{}.log", LOG_KINDS[idx]));
        let file = OpenOptions::new().create(true).append(true).open(&path)?;
        let bytes = file.metadata().map(|m| m.len()).unwrap_or(0);
        self.files[idx] = Some(WriterFile { file, bytes });
        Ok(())
    }

    fn rotate(&mut self, idx: usize) -> std::io::Result<()> {
        self.files[idx] = None;
        let dir = self.base.join(&self.opts.dir);
        let name = LOG_KINDS[idx];
        // max_files counts the current file plus rotated backups.
        let backups = self.opts.max_files.max(1) - 1;
        let current = dir.join(format!("{name}.log"));
        if backups == 0 {
            let _ = std::fs::remove_file(&current);
        } else {
            let _ = std::fs::remove_file(dir.join(format!("{name}.log.{backups}")));
            for i in (1..backups).rev() {
                let from = dir.join(format!("{name}.log.{i}"));
                let to = dir.join(format!("{name}.log.{}", i + 1));
                if from.exists() {
                    let _ = std::fs::rename(&from, &to);
                }
            }
            if current.exists() {
                let _ = std::fs::rename(&current, dir.join(format!("{name}.log.1")));
            }
        }
        self.open(idx)
    }

    fn write(&mut self, kind: &'static str, line: &str) {
        if !self.opts.enabled {
            return;
        }
        let Some(idx) = LOG_KINDS.iter().position(|k| *k == kind) else { return };
        if self.files[idx].is_none() && self.open(idx).is_err() {
            return;
        }
        let max = self.opts.max_file_bytes.max(4096);
        let len = line.len() as u64 + 1;
        let over = self.files[idx].as_ref().is_some_and(|f| f.bytes > 0 && f.bytes + len > max);
        if over && self.rotate(idx).is_err() {
            return;
        }
        if let Some(wf) = self.files[idx].as_mut() {
            if wf.file.write_all(line.as_bytes()).is_ok() && wf.file.write_all(b"\n").is_ok() {
                wf.bytes += len;
            } else {
                // Broken handle (disk full, file removed): drop it and retry on the next line.
                self.files[idx] = None;
            }
        }
    }
}

/// Optional asynchronous JSON-lines writer shared by the pipeline log and the activity feed.
pub struct FileLog {
    tx: SyncSender<FileCmd>,
    enabled: AtomicBool,
    dropped: AtomicU64,
    handle: Mutex<Option<JoinHandle<()>>>,
}

impl FileLog {
    /// Starts the writer thread. Never fails: if the directory cannot be created the writer
    /// simply retries per line and drops records it cannot write.
    pub fn start(base_dir: PathBuf, opts: FileLogOptions) -> Arc<Self> {
        let (tx, rx) = sync_channel::<FileCmd>(LOG_QUEUE);
        let enabled = opts.enabled;
        let mut writer = Writer { base: base_dir, opts, files: [None, None] };
        let handle = std::thread::Builder::new()
            .name("shortstube-log".into())
            .spawn(move || {
                for cmd in rx {
                    match cmd {
                        FileCmd::Line(kind, line) => writer.write(kind, &line),
                        FileCmd::Reconfigure(opts) => {
                            // Changing the directory or limits closes handles so they reopen lazily.
                            writer.files = [None, None];
                            writer.opts = opts;
                        }
                        FileCmd::Flush(ack) => {
                            if let Some(f) = writer.files[0].as_mut() {
                                let _ = f.file.flush();
                            }
                            if let Some(f) = writer.files[1].as_mut() {
                                let _ = f.file.flush();
                            }
                            let _ = ack.send(());
                        }
                        FileCmd::Truncate(kind, ack) => {
                            // Only the requested kind is removed: clearing the task log must not
                            // wipe the activity history on disk (or vice versa).
                            if let Some(idx) = LOG_KINDS.iter().position(|k| *k == kind) {
                                writer.files[idx] = None;
                                let dir = writer.base.join(&writer.opts.dir);
                                let _ = std::fs::remove_file(dir.join(format!("{kind}.log")));
                                for i in 1..=writer.opts.max_files {
                                    let _ = std::fs::remove_file(dir.join(format!("{kind}.log.{i}")));
                                }
                            }
                            let _ = ack.send(());
                        }
                    }
                }
            })
            .ok();
        Arc::new(Self {
            tx,
            enabled: AtomicBool::new(enabled),
            dropped: AtomicU64::new(0),
            handle: Mutex::new(handle),
        })
    }

    pub fn enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    /// Applies new options: toggles the enabled flag immediately and asks the writer thread to
    /// switch directory/limits. Waits (bounded) for the writer to acknowledge so the flag and
    /// the writer state can never diverge, even when the queue is full.
    pub fn reconfigure(&self, opts: FileLogOptions) {
        self.enabled.store(opts.enabled, Ordering::Relaxed);
        let (tx, rx) = std::sync::mpsc::channel();
        // Try to append after a Flush marker so earlier lines stay in the old configuration.
        if self.tx.try_send(FileCmd::Flush(tx)).is_ok() {
            let _ = rx.recv_timeout(std::time::Duration::from_millis(500));
        }
        // Reconfigure is small; retry briefly so a momentarily full queue cannot strand the flag.
        for _ in 0..50 {
            match self.tx.try_send(FileCmd::Reconfigure(opts.clone())) {
                Ok(()) => return,
                Err(TrySendError::Full(_)) => std::thread::sleep(std::time::Duration::from_millis(10)),
                Err(TrySendError::Disconnected(_)) => return,
            }
        }
    }

    /// Removes the on-disk files of one log kind ("pipeline" or "activity"), including rotated
    /// backups. Waits for the writer to finish queued lines first so nothing recreates the file
    /// afterwards. The other kind is deliberately untouched.
    pub fn truncate_files(&self, kind: &'static str) {
        if !LOG_KINDS.contains(&kind) {
            return;
        }
        if !self.enabled() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        if self.tx.try_send(FileCmd::Flush(tx)).is_ok() {
            let _ = rx.recv_timeout(std::time::Duration::from_millis(500));
        }
        let (tx2, rx2) = std::sync::mpsc::channel();
        if self.tx.try_send(FileCmd::Truncate(kind, tx2)).is_ok() {
            let _ = rx2.recv_timeout(std::time::Duration::from_millis(500));
        }
    }

    /// Waits (bounded) until lines queued so far have been written. Used on shutdown and in tests.
    pub fn flush(&self) {
        if !self.enabled() {
            return;
        }
        let (tx, rx) = std::sync::mpsc::channel();
        if self.tx.try_send(FileCmd::Flush(tx)).is_ok() {
            let _ = rx.recv_timeout(std::time::Duration::from_millis(500));
        }
    }

    /// Queues one JSON line. Never blocks: if the queue is full the line is dropped and counted.
    fn push(&self, kind: &'static str, line: String) {
        if !self.enabled() {
            return;
        }
        match self.tx.try_send(FileCmd::Line(kind, line)) {
            Ok(()) => {}
            Err(TrySendError::Full(_)) | Err(TrySendError::Disconnected(_)) => {
                self.dropped.fetch_add(1, Ordering::Relaxed);
            }
        }
    }

    pub fn dropped(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

}

impl Drop for FileLog {
    fn drop(&mut self) {
        // Dropping `tx` ends the writer loop; wait so queued lines reach the file.
        if let Some(h) = self.handle.lock().unwrap_or_else(|e| e.into_inner()).take() {
            // tx is still alive inside self, so the loop would wait forever; mark a sentinel by
            // replacing tx with a fresh channel whose receiver is dropped immediately.
            let (dead_tx, dead_rx) = sync_channel::<FileCmd>(1);
            drop(dead_rx);
            self.tx = dead_tx;
            let _ = h.join();
        }
    }
}

/// Reads the newest `limit` parseable JSON lines from `<base>/<dir>/<kind>.log` (oldest first).
/// Used at startup so a restart with logging enabled shows recent history again.
pub fn load_recent<T: DeserializeOwned>(base: &Path, dir: &Path, kind: &str, limit: usize) -> Vec<T> {
    // Read current file plus rotated backups oldest-first so the newest `limit` records survive
    // a restart after rotation; reading only `<kind>.log` would hide older history on disk.
    let folder = base.join(dir);
    let mut paths: Vec<PathBuf> = Vec::new();
    for i in (1..=50).rev() {
        let p = folder.join(format!("{kind}.log.{i}"));
        if p.exists() {
            paths.push(p);
        }
    }
    paths.push(folder.join(format!("{kind}.log")));
    let mut out: Vec<T> = Vec::new();
    for path in paths {
        let Ok(raw) = std::fs::read_to_string(&path) else { continue };
        for line in raw.lines() {
            if let Ok(item) = serde_json::from_str::<T>(line) {
                out.push(item);
            }
        }
    }
    if out.len() > limit {
        out.drain(0..out.len() - limit);
    }
    out
}

/// Shared in-memory logs for one pipeline run: the live log plus the final summary lists.
#[derive(Clone, Debug, Default, Serialize)]
pub struct PipelineLogSummary {
    pub total: usize,
    pub info: usize,
    pub warn: usize,
    pub error: usize,
    /// Newest warnings/last errors kept per run. Bounded in memory: when the list is full the
    /// oldest entry is dropped and counted in `warnings_dropped`/`errors_dropped` (never a
    /// silently truncated list pretending to be complete).
    pub warnings: Vec<Msg>,
    pub errors: Vec<Msg>,
    pub warnings_dropped: usize,
    pub errors_dropped: usize,
}

/// Most warnings/errors kept per run in the summary (older ones are dropped and counted).
pub const SUMMARY_LIST_LIMIT: usize = 200;
/// Longest message stored in the summary lists (keeps a million bad files from costing memory).
const SUMMARY_MSG_MAX: usize = 400;

fn push_capped(list: &mut Vec<Msg>, dropped: &mut usize, mut msg: Msg) {
    if msg.msg.chars().count() > SUMMARY_MSG_MAX {
        msg.msg = msg.msg.chars().take(SUMMARY_MSG_MAX).collect::<String>() + "…";
    }
    list.push(msg);
    if list.len() > SUMMARY_LIST_LIMIT {
        let over = list.len() - SUMMARY_LIST_LIMIT;
        list.drain(0..over);
        *dropped += over;
    }
}

pub struct PipelineLogs {
    pub lines: LogBuffer<LogEntry>,
    pub summary: Mutex<PipelineLogSummary>,
    file: Mutex<Option<Arc<FileLog>>>,
}

impl Default for PipelineLogs {
    fn default() -> Self {
        Self::new(DEFAULT_LOG_LIMIT)
    }
}

impl PipelineLogs {
    pub fn new(limit: usize) -> Self {
        Self {
            lines: LogBuffer::with_limit(limit),
            summary: Mutex::new(PipelineLogSummary::default()),
            file: Mutex::new(None),
        }
    }

    /// Attaches the optional disk writer (existing records in the file are loaded by the caller).
    pub fn attach_file(&self, file: Arc<FileLog>) {
        *self.file.lock().unwrap_or_else(|e| e.into_inner()) = Some(file);
    }

    /// Restores records read from the log file at startup, oldest first.
    pub fn restore(&self, entries: Vec<LogEntry>) {
        for e in entries {
            self.lines.push(e);
        }
    }

    /// Logs a translatable message: `key` + `args` for the client, `msg` as the text fallback.
    pub fn log_k(&self, level: &str, key: &str, args: Vec<String>, msg: impl Into<String>) {
        self.log_msg(level, Msg::keyed(key, args, msg));
    }

    fn log_msg(&self, level: &str, msg: Msg) {
        let level = match level {
            LEVEL_WARN => LEVEL_WARN,
            LEVEL_ERROR => LEVEL_ERROR,
            _ => LEVEL_INFO,
        };
        let entry = LogEntry {
            ts: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            level: level.to_string(),
            msg: msg.msg.clone(),
            key: msg.key.clone(),
            args: msg.args.clone(),
        };
        self.lines.push(entry.clone());
        let file = self.file.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(f) = file {
            if let Ok(line) = serde_json::to_string(&entry) {
                f.push("pipeline", line);
            }
        }
        let mut sum = self.summary.lock().unwrap();
        sum.total += 1;
        match level {
            LEVEL_WARN => {
                sum.warn += 1;
                let PipelineLogSummary { warnings, warnings_dropped, .. } = &mut *sum;
                push_capped(warnings, warnings_dropped, msg);
            }
            LEVEL_ERROR => {
                sum.error += 1;
                let PipelineLogSummary { errors, errors_dropped, .. } = &mut *sum;
                push_capped(errors, errors_dropped, msg);
            }
            _ => sum.info += 1,
        }
    }

    pub fn info_k(&self, key: &str, args: Vec<String>, msg: impl Into<String>) {
        self.log_k(LEVEL_INFO, key, args, msg);
    }
    pub fn warn_k(&self, key: &str, args: Vec<String>, msg: impl Into<String>) {
        self.log_k(LEVEL_WARN, key, args, msg);
    }
    pub fn error_k(&self, key: &str, args: Vec<String>, msg: impl Into<String>) {
        self.log_k(LEVEL_ERROR, key, args, msg);
    }

    /// Resets the per-run summary counters and lists before a new run starts (the visible log keeps
    /// its history up to the ring limit).
    pub fn begin_run(&self) {
        let mut sum = self.summary.lock().unwrap();
        *sum = PipelineLogSummary::default();
    }

    pub fn snapshot(&self) -> (Vec<LogEntry>, PipelineLogSummary) {
        let lines = self.lines.snapshot();
        // Counters are cumulative for the run; they are NOT recomputed from the visible ring
        // window (that made the summary contradict the retained warnings/errors lists).
        let sum = self.summary.lock().unwrap().clone();
        (lines, sum)
    }

    pub fn filtered(&self, level: Option<&str>) -> (Vec<LogEntry>, PipelineLogSummary) {
        let (lines, sum) = self.snapshot();
        match level {
            Some(want) => (lines.into_iter().filter(|l| l.level == want).collect(), sum),
            None => (lines, sum),
        }
    }
}

/// Activity feed: login, playback, favorites and admin operations.
pub struct ActivityLog {
    pub lines: LogBuffer<ActivityEntry>,
    file: Mutex<Option<Arc<FileLog>>>,
}

impl Default for ActivityLog {
    fn default() -> Self {
        Self::new(DEFAULT_LOG_LIMIT)
    }
}

impl ActivityLog {
    pub fn new(limit: usize) -> Self {
        Self { lines: LogBuffer::with_limit(limit), file: Mutex::new(None) }
    }

    pub fn attach_file(&self, file: Arc<FileLog>) {
        *self.file.lock().unwrap_or_else(|e| e.into_inner()) = Some(file);
    }

    pub fn restore(&self, entries: Vec<ActivityEntry>) {
        for e in entries {
            self.lines.push(e);
        }
    }

    /// Activity entry with an i18n key (server Chinese text stays as the fallback).
    pub fn record_k(&self, level: &str, who: &str, key: &str, args: Vec<String>, msg: impl Into<String>) {
        self.record_msg(level, who, Msg::keyed(key, args, msg));
    }

    fn record_msg(&self, level: &str, who: &str, msg: Msg) {
        let level = match level {
            LEVEL_WARN => LEVEL_WARN,
            LEVEL_ERROR => LEVEL_ERROR,
            _ => LEVEL_INFO,
        };
        let entry = ActivityEntry {
            ts: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            level: level.to_string(),
            who: who.to_string(),
            msg: msg.msg,
            key: msg.key,
            args: msg.args,
        };
        self.lines.push(entry.clone());
        let file = self.file.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(f) = file {
            if let Ok(line) = serde_json::to_string(&entry) {
                f.push("activity", line);
            }
        }
    }

    pub fn info_k(&self, who: &str, key: &str, args: Vec<String>, msg: impl Into<String>) {
        self.record_k(LEVEL_INFO, who, key, args, msg);
    }
    pub fn warn_k(&self, who: &str, key: &str, args: Vec<String>, msg: impl Into<String>) {
        self.record_k(LEVEL_WARN, who, key, args, msg);
    }
    pub fn error_k(&self, who: &str, key: &str, args: Vec<String>, msg: impl Into<String>) {
        self.record_k(LEVEL_ERROR, who, key, args, msg);
    }

    pub fn snapshot(&self) -> Vec<ActivityEntry> {
        self.lines.snapshot()
    }

    pub fn filtered(&self, level: Option<&str>) -> Vec<ActivityEntry> {
        let all = self.snapshot();
        match level {
            Some(want) => all.into_iter().filter(|l| l.level == want).collect(),
            None => all,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_buffer_drops_oldest_beyond_limit() {
        let buf: LogBuffer<u32> = LogBuffer::with_limit(3);
        for i in 0..6 {
            buf.push(i);
        }
        assert_eq!(buf.snapshot(), vec![3, 4, 5]);
        buf.set_limit(2);
        assert_eq!(buf.snapshot(), vec![4, 5]);
        buf.set_limit(0); // 0 falls back to the default
        assert_eq!(buf.limit(), DEFAULT_LOG_LIMIT);
    }

    #[test]
    fn pipeline_logs_count_levels_and_keep_lists() {
        let logs = PipelineLogs::new(10);
        logs.begin_run();
        logs.info_k("", Vec::new(), "start");
        logs.warn_k("", Vec::new(), "bad probe");
        logs.error_k("", Vec::new(), "ffmpeg failed");
        let (lines, sum) = logs.snapshot();
        assert_eq!(lines.len(), 3);
        assert_eq!((sum.info, sum.warn, sum.error), (1, 1, 1));
        assert_eq!(sum.warnings[0].msg, "bad probe");
        assert_eq!(sum.errors[0].msg, "ffmpeg failed");
        assert_eq!(logs.filtered(Some("error")).0.len(), 1);
        // Starting another run clears the summary lists but keeps the visible history.
        logs.begin_run();
        let (_lines, sum) = logs.snapshot();
        assert!(sum.warnings.is_empty() && sum.errors.is_empty());
    }

    #[test]
    fn activity_filters_and_limit() {
        let act = ActivityLog::new(2);
        act.info_k("alice", "", Vec::new(), "登录");
        act.warn_k("bob", "", Vec::new(), "播放失败");
        act.error_k("carol", "", Vec::new(), "无权访问");
        assert_eq!(act.snapshot().len(), 2);
        assert_eq!(act.filtered(Some("error")).len(), 1);
        assert_eq!(act.filtered(None).last().unwrap().who, "carol");
    }

    #[test]
    fn summary_lists_evict_oldest_and_are_not_windowed() {
        let logs = PipelineLogs::new(10);
        logs.begin_run();
        for i in 0..(SUMMARY_LIST_LIMIT + 5) {
            logs.warn_k("", Vec::new(), format!("w{i}"));
        }
        let (lines, sum) = logs.snapshot();
        assert_eq!(lines.len(), 10, "visible ring stays at its own limit");
        assert_eq!(sum.warn, SUMMARY_LIST_LIMIT + 5, "count is cumulative");
        assert_eq!(sum.warnings.len(), SUMMARY_LIST_LIMIT);
        assert_eq!(sum.warnings[0].msg, "w5", "oldest five evicted");
        assert_eq!(sum.warnings_dropped, 5);
    }
}

#[cfg(test)]
mod file_tests {
    use super::*;
    use std::time::Duration;

    fn tmp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("shortstube-logs-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn wait_for(path: &Path, want_at_least: usize) -> String {
        for _ in 0..200 {
            if let Ok(s) = std::fs::read_to_string(path) {
                if s.lines().count() >= want_at_least {
                    return s;
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        std::fs::read_to_string(path).unwrap_or_default()
    }

    #[test]
    fn disabled_writes_nothing() {
        let base = tmp_dir("off");
        let opts = FileLogOptions { enabled: false, dir: PathBuf::from("logs"), ..Default::default() };
        let fl = FileLog::start(base.clone(), opts);
        let logs = PipelineLogs::new(10);
        logs.attach_file(Arc::clone(&fl));
        logs.info_k("", Vec::new(), "hello");
        fl.flush();
        drop(fl);
        assert!(!base.join("logs/pipeline.log").exists(), "disabled logging must not create files");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn enabled_appends_json_lines_for_both_kinds() {
        let base = tmp_dir("on");
        let opts = FileLogOptions { enabled: true, dir: PathBuf::from("logs"), max_file_bytes: 1 << 20, max_files: 3 };
        let fl = FileLog::start(base.clone(), opts.clone());
        let logs = PipelineLogs::new(10);
        let act = ActivityLog::new(10);
        logs.attach_file(Arc::clone(&fl));
        act.attach_file(Arc::clone(&fl));
        logs.info_k("scan.start", vec!["x".into()], "开始扫描");
        act.info_k("alice", "act.login", Vec::new(), "登录");
        fl.flush();
        let p = wait_for(&base.join("logs/pipeline.log"), 1);
        let a = wait_for(&base.join("logs/activity.log"), 1);
        let pe: LogEntry = serde_json::from_str(p.lines().next().unwrap()).unwrap();
        assert_eq!(pe.key, "scan.start");
        assert_eq!(pe.args, vec!["x".to_string()]);
        let ae: ActivityEntry = serde_json::from_str(a.lines().next().unwrap()).unwrap();
        assert_eq!(ae.who, "alice");
        // Restart-time restore reads them back.
        drop(logs);
        drop(act);
        drop(fl);
        let restored: Vec<LogEntry> = load_recent(&base, &opts.dir, "pipeline", 10);
        assert_eq!(restored.len(), 1);
        assert_eq!(restored[0].msg, "开始扫描");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn rotates_and_keeps_configured_files() {
        let base = tmp_dir("rot");
        let opts = FileLogOptions { enabled: true, dir: PathBuf::from("logs"), max_file_bytes: 4096, max_files: 3 };
        let fl = FileLog::start(base.clone(), opts);
        let logs = PipelineLogs::new(10);
        logs.attach_file(Arc::clone(&fl));
        // Each line is ~200 bytes; 100 lines force several rotations at 4 KiB.
        for i in 0..100 {
            logs.info_k("", Vec::new(), format!("line-{i:03}-{}", "x".repeat(150)));
        }
        fl.flush();
        drop(logs);
        drop(fl);
        let dir = base.join("logs");
        assert!(dir.join("pipeline.log").exists());
        assert!(dir.join("pipeline.log.1").exists());
        assert!(dir.join("pipeline.log.2").exists());
        assert!(!dir.join("pipeline.log.3").exists(), "at most max_files files (current + 2 backups)");
        for f in ["pipeline.log", "pipeline.log.1", "pipeline.log.2"] {
            let len = std::fs::metadata(dir.join(f)).unwrap().len();
            assert!(len <= 4096 + 4096, "{f} should stay near the limit, got {len}");
        }
        // No JSON line was cut in half: every line in every file parses.
        for f in ["pipeline.log", "pipeline.log.1", "pipeline.log.2"] {
            for line in std::fs::read_to_string(dir.join(f)).unwrap().lines() {
                serde_json::from_str::<LogEntry>(line).expect("line must be complete JSON");
            }
        }
        let _ = std::fs::remove_dir_all(&base);
    }

#[test]
    fn truncate_files_removes_disk_logs() {
        let base = tmp_dir("trunc");
        let fl = FileLog::start(base.clone(), FileLogOptions { enabled: true, ..Default::default() });
        let logs = PipelineLogs::new(10);
        let act = ActivityLog::new(10);
        logs.attach_file(Arc::clone(&fl));
        act.attach_file(Arc::clone(&fl));
        logs.info_k("", Vec::new(), "line-one");
        act.info_k("bob", "", Vec::new(), "login");
        fl.flush();
        assert!(base.join("logs/pipeline.log").exists());
        assert!(base.join("logs/activity.log").exists());
        // Admin "clear": memory + disk must both forget.
        logs.lines.clear();
        act.lines.clear();
        fl.truncate_files("pipeline");
        assert!(!base.join("logs/pipeline.log").exists(), "pipeline.log must be removed");
        assert!(base.join("logs/activity.log").exists(), "clearing the task log must NOT touch the activity file");
        // Clearing the other kind removes only its own file.
        fl.truncate_files("activity");
        assert!(!base.join("logs/activity.log").exists(), "activity.log must be removed");
        // Unknown kinds are rejected, nothing throws.
        fl.truncate_files("bogus");
        // The writer keeps working afterwards: new lines create fresh files.
        logs.info_k("", Vec::new(), "after-clear");
        fl.flush();
        let content = std::fs::read_to_string(base.join("logs/pipeline.log")).unwrap();
        assert!(content.contains("after-clear"));
        assert!(!content.contains("line-one"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn reconfigure_survives_full_queue() {
        let base = tmp_dir("reconf-full");
        let fl = FileLog::start(base.clone(), FileLogOptions { enabled: false, ..Default::default() });
        // Flood the queue while disabled (push() no-ops when disabled, so instead toggle on and
        // flood, then disable: the disable must land even with a full queue).
        fl.reconfigure(FileLogOptions { enabled: true, ..Default::default() });
        let logs = PipelineLogs::new(10);
        logs.attach_file(Arc::clone(&fl));
        for i in 0..(LOG_QUEUE + 50) {
            logs.info_k("", Vec::new(), format!("flood-{i}"));
        }
        fl.reconfigure(FileLogOptions { enabled: false, ..Default::default() });
        assert!(!fl.enabled(), "disable must land even after a queue flood");
        logs.info_k("", Vec::new(), "must-not-write");
        std::thread::sleep(Duration::from_millis(120));
        let path = base.join("logs/pipeline.log");
        if path.exists() {
            let content = std::fs::read_to_string(&path).unwrap();
            assert!(!content.contains("must-not-write"));
        }
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn reconfigure_can_turn_logging_off_and_on() {
        let base = tmp_dir("reconf");
        let fl = FileLog::start(base.clone(), FileLogOptions { enabled: false, ..Default::default() });
        let logs = PipelineLogs::new(10);
        logs.attach_file(Arc::clone(&fl));
        logs.info_k("", Vec::new(), "before");
        fl.reconfigure(FileLogOptions { enabled: true, ..Default::default() });
        assert!(fl.enabled());
        logs.info_k("", Vec::new(), "after");
        fl.flush();
        let content = wait_for(&base.join("logs/pipeline.log"), 1);
        assert!(content.contains("after"));
        assert!(!content.contains("before"));
        fl.reconfigure(FileLogOptions { enabled: false, ..Default::default() });
        assert!(!fl.enabled());
        logs.info_k("", Vec::new(), "off-again");
        fl.flush();
        std::thread::sleep(Duration::from_millis(50));
        let content = std::fs::read_to_string(base.join("logs/pipeline.log")).unwrap();
        assert!(!content.contains("off-again"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn restore_reads_rotated_backups_too() {
        let base = tmp_dir("restore");
        let dir = PathBuf::from("logs");
        let opts = FileLogOptions { enabled: true, dir: dir.clone(), max_file_bytes: 4096, max_files: 3 };
        let fl = FileLog::start(base.clone(), opts);
        let logs = PipelineLogs::new(10);
        logs.attach_file(Arc::clone(&fl));
        for i in 0..100 {
            logs.info_k("", Vec::new(), format!("line-{i:03}-{}", "x".repeat(150)));
        }
        fl.flush();
        drop(logs);
        drop(fl);
        let all: Vec<LogEntry> = load_recent(&base, &dir, "pipeline", 100);
        assert!(all.len() >= 25, "rotated backups should be included, got {}", all.len());
        let last: Vec<LogEntry> = load_recent(&base, &dir, "pipeline", 5);
        assert_eq!(last.len(), 5);
        assert!(last[4].msg.contains("line-099"), "newest record must be last: {}", last[4].msg);
        let _ = std::fs::remove_dir_all(&base);
    }
}
