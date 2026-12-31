//! Shared state and library visibility rules.

use crate::config::{Config, Library};
use crate::db::{Db, User};
use crate::logs::{ActivityLog, PipelineLogs};
use crate::pipeline::PipelineState;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

pub struct AppState {
    pub cfg: Arc<RwLock<Arc<Config>>>,
    pub cfg_path: PathBuf,
    pub db: Db,
    /// Mandatory pre-processing pipeline (scan -> probe -> transcode -> cover -> publish).
    pub pipeline: Arc<PipelineState>,
    /// Pipeline log (bounded ring buffer; also written to disk only when `[logging] enabled`).
    pub logs: Arc<PipelineLogs>,
    /// Activity feed (bounded ring buffer; also written to disk only when `[logging] enabled`).
    pub activity: Arc<ActivityLog>,
    /// Optional asynchronous log file writer shared by both logs above.
    pub file_log: Arc<crate::logs::FileLog>,
    pub data_dir: PathBuf,
    pub web_dir: PathBuf,
    /// Online heartbeats: presence key -> last heartbeat (Unix seconds). In-memory only.
    pub presence: Mutex<HashMap<String, i64>>,
    /// Login/registration/global rate limits. In-memory only.
    pub rate: crate::rate_limit::RateLimiter,
    /// Thumbnails being extracted on demand: media ids (prevents duplicate ffmpeg work).
    pub thumb_inflight: Mutex<HashSet<i64>>,
    /// Global cap on concurrent on-demand cover extraction: a feed page can otherwise start one
    /// ffmpeg per tile (24+) at once, which overloads a spinning disk.
    pub thumb_gate: Arc<tokio::sync::Semaphore>,
}

impl AppState {
    pub fn config(&self) -> Arc<Config> { Arc::clone(&self.cfg.read().unwrap()) }

    /// Runs a database closure on the blocking pool.
    ///
    /// `Db::acquire()` waits on a condition variable, so calling it directly from a handler stalls
    /// an async worker whenever the pool is exhausted. Every query that can touch many rows or
    /// take a write lock must go through this helper; only trivial single-row reads may stay
    /// inline.
    pub async fn db_blocking<T, F>(&self, f: F) -> anyhow::Result<T>
    where
        F: FnOnce(&Db) -> anyhow::Result<T> + Send + 'static,
        T: Send + 'static,
    {
        let db = self.db.clone();
        tokio::task::spawn_blocking(move || f(&db))
            .await
            .map_err(|e| anyhow::anyhow!("数据库任务失败：{e}"))?
    }

    pub fn library(&self, id: &str) -> Option<Library> {
        self.config().libraries.iter().find(|l| l.id == id).cloned()
    }

    /// Libraries visible to a user. Administrators see all; empty allowed_users means all signed-in users;
    /// anonymous visitors see public libraries only.
    pub fn visible_libraries(&self, user: Option<&User>) -> Vec<Library> {
        let cfg = self.config();
        cfg.libraries
            .iter()
            .filter(|lib| match user {
                Some(u) if u.role == "admin" => true,
                // Usernames are COLLATE NOCASE in the schema, so matching is case-insensitive too
                // ("Alice" in allowed_users admits "alice").
                Some(u) => lib.allowed_users.is_empty() || lib.allowed_users.iter().any(|n| n.eq_ignore_ascii_case(&u.username)),
                // Anonymous visitors only see public libraries (empty allowed_users).
                None => lib.allowed_users.is_empty(),
            })
            .cloned()
            .collect()
    }

    pub fn video_root(&self, library_id: &str) -> Option<PathBuf> {
        self.library(library_id).map(|l| PathBuf::from(l.path))
    }

    /// Thumbnail path: data/thumbs/<media_id>.jpg.
    pub fn thumb_path(&self, media_id: i64) -> PathBuf {
        self.data_dir.join("thumbs").join(format!("{media_id}.jpg"))
    }
}
