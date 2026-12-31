//! In-memory ring buffers for the admin page: pipeline logs and the activity feed.
//!
//! Nothing is written to disk. Both buffers keep a bounded number of the newest records
//! (default 500) and drop the oldest record whenever the limit is exceeded.

use serde::Serialize;
use std::collections::VecDeque;
use std::sync::Mutex;

/// Default capacity of each in-memory buffer.
pub const DEFAULT_LOG_LIMIT: usize = 500;

pub const LEVEL_INFO: &str = "info";
pub const LEVEL_WARN: &str = "warn";
pub const LEVEL_ERROR: &str = "error";

#[derive(Clone, Debug, Serialize)]
pub struct LogEntry {
    pub ts: String,
    pub level: String,
    pub msg: String,
    /// i18n key for the message ("scan.done"); empty for free-form text.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub key: String,
    /// Positional arguments for `key` ({0}, {1}, ...).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
}

#[derive(Clone, Debug, Serialize)]
pub struct ActivityEntry {
    pub ts: String,
    pub level: String,
    pub who: String,
    pub msg: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub key: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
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
        self.lines.push(entry);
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

/// Activity feed: login, playback, favorites and admin operations, in memory only.
pub struct ActivityLog {
    pub lines: LogBuffer<ActivityEntry>,
}

impl Default for ActivityLog {
    fn default() -> Self {
        Self::new(DEFAULT_LOG_LIMIT)
    }
}

impl ActivityLog {
    pub fn new(limit: usize) -> Self {
        Self { lines: LogBuffer::with_limit(limit) }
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
        self.lines.push(ActivityEntry {
            ts: chrono::Local::now().format("%Y-%m-%d %H:%M:%S").to_string(),
            level: level.to_string(),
            who: who.to_string(),
            msg: msg.msg,
            key: msg.key,
            args: msg.args,
        });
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
