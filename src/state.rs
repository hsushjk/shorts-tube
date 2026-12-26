//! Shared state and library visibility rules.

use crate::config::{Config, Library};
use crate::db::{Db, User};
use crate::scan::ScanState;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

pub struct AppState {
    pub cfg: Arc<RwLock<Arc<Config>>>,
    pub cfg_path: PathBuf,
    pub db: Db,
    pub scan: Arc<ScanState>,
    pub data_dir: PathBuf,
    pub web_dir: PathBuf,
    /// Online heartbeats: signed-in user -> last heartbeat (Unix seconds). In-memory only.
    pub presence: Mutex<HashMap<String, i64>>,
    /// Login/registration rate limits: key -> attempt timestamps in the current window. In-memory only.
    pub rate: Mutex<HashMap<String, Vec<i64>>>,
    /// PID of the conversion process currently running, used to stop it when the library changes.
    pub transcode_child: Mutex<Option<u32>>,
    /// Suspends the background conversion worker while a scan or library change is in progress.
    pub transcode_paused: std::sync::atomic::AtomicBool,
    /// Thumbnails being extracted on demand: media ids (prevents duplicate ffmpeg work).
    pub thumb_inflight: Mutex<HashSet<i64>>,
}

impl AppState {
    pub fn config(&self) -> Arc<Config> { Arc::clone(&self.cfg.read().unwrap()) }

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
                Some(u) => lib.allowed_users.is_empty() || lib.allowed_users.iter().any(|n| n == &u.username),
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
