//! SQLite storage layer: users, sessions, media index, likes, watch history, and scan records.
//!
//! The media index is persisted in SQLite and reused on startup without rescanning;
//! scanning is an explicit operation supporting incremental additions and removals.

use anyhow::Result;
use rusqlite::Connection;
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

mod media;
mod schema;
mod settings;
mod social;
#[cfg(test)]
mod tests;
mod users;



#[derive(Clone)]
pub struct Db {
    pool: Arc<Pool>,
    /// Whether the trigram FTS5 index exists; falls back to LIKE search when false.
    fts: Arc<std::sync::atomic::AtomicBool>,
}

/// A small pool of SQLite connections.
///
/// SQLite in WAL mode allows many concurrent readers alongside a single writer. Sharing one
/// `Mutex<Connection>` serialised the entire application (feeds, posters, presence, the scan
/// pipeline) behind one lock. The pool keeps the single-writer guarantee — write transactions
/// still serialise through `busy_timeout` — while letting reads run in parallel.
struct Pool {
    path: std::path::PathBuf,
    max: usize,
    idle: Mutex<Vec<Connection>>,
    live: Mutex<usize>,
    cv: std::sync::Condvar,
}

/// Borrowed connection returned to the pool on drop.
pub(crate) struct ConnGuard<'a> {
    pool: &'a Pool,
    conn: Option<Connection>,
}

impl std::ops::Deref for ConnGuard<'_> {
    type Target = Connection;
    fn deref(&self) -> &Connection {
        self.conn.as_ref().expect("连接已被归还")
    }
}

impl Drop for ConnGuard<'_> {
    fn drop(&mut self) {
        if let Some(c) = self.conn.take() {
            {
                let mut idle = self.pool.idle.lock().unwrap_or_else(|e| e.into_inner());
                idle.push(c);
            }
            self.pool.cv.notify_one();
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct User {
    pub id: i64,
    pub username: String,
    pub role: String,
    pub created_at: String,
}

/// Index states: playable, waiting for transcoding, or a retained original replaced by a copy.
pub const STATUS_READY: i64 = 0;
pub const STATUS_PENDING: i64 = 1;
pub const STATUS_RETIRED: i64 = 2;

/// Opens one connection with the pragmas and the deterministic shuffle function every connection
/// needs. Called once for the initial connection and again whenever the pool grows.
fn open_conn(path: &Path) -> Result<Connection> {
    let conn = Connection::open(path)?;
    conn.pragma_update(None, "journal_mode", "WAL")?;
    conn.pragma_update(None, "synchronous", "NORMAL")?;
    conn.pragma_update(None, "foreign_keys", "ON")?;
    // Wait up to 5s for a writer instead of failing instantly with SQLITE_BUSY.
    conn.pragma_update(None, "busy_timeout", 5000)?;
    // Deterministic feed hash: st_rank(seed, id) = splitmix64(id + seed * golden ratio).
    // Registered as a SQLite scalar function so ORDER BY st_rank(?, id) shuffles inside SQL.
    conn.create_scalar_function(
        "st_rank",
        2,
        rusqlite::functions::FunctionFlags::SQLITE_DETERMINISTIC
            | rusqlite::functions::FunctionFlags::SQLITE_UTF8,
        |ctx| {
            let seed = ctx.get::<i64>(0)? as u64;
            let id = ctx.get::<i64>(1)? as u64;
            Ok(rank_hash(seed, id))
        },
    )?;
    Ok(conn)
}
/// One row of the admin "问题文件" list: (id, library_id, folder, file_name, mtime).
pub type ProblemRow = (i64, String, String, String, i64);

#[derive(Debug, Clone, Serialize)]
pub struct VideoRow {
    pub id: i64,
    pub library_id: String,
    pub rel_path: String,
    /// Relative directory path (empty string = library root).
    pub folder: String,
    pub file_name: String,
    pub size: i64,
    pub mtime: i64,
    pub has_ass: bool,
    pub thumb_ready: bool,
    /// Sidecar subtitle/danmaku tracks (JSON array, see subs.rs).
    pub subs: String,
    /// Video codec reported by ffprobe during the scan (empty until probed).
    pub vcodec: String,
    /// Audio codec reported by ffprobe during the scan (empty when there is no audio track).
    pub acodec: String,
    /// Coded width reported by ffprobe (0 until probed).
    pub width: i64,
    /// Coded height reported by ffprobe (0 until probed).
    pub height: i64,
    /// See STATUS_*; only STATUS_READY entries are listed or played.
    pub status: i64,
}
impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = open_conn(path)?;
        // The database holds password hashes and session tokens: keep it owner-only.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        }
        let db = Db {
            pool: Arc::new(Pool {
                path: path.to_path_buf(),
                max: 8,
                idle: Mutex::new(vec![conn]),
                live: Mutex::new(1),
                cv: std::sync::Condvar::new(),
            }),
            fts: Arc::new(std::sync::atomic::AtomicBool::new(false)),
        };
        db.migrate()?;
        Ok(db)
    }

    pub(super) fn set_fts_available(&self, on: bool) {
        self.fts.store(on, std::sync::atomic::Ordering::Relaxed);
    }

    pub(super) fn fts_available(&self) -> bool {
        self.fts.load(std::sync::atomic::Ordering::Relaxed)
    }

    /// (indexed rows, media rows) for diagnostics / tests.
    #[cfg(test)]
    pub fn fts_counts(&self) -> (i64, i64) {
        let c = self.acquire();
        let fts = c.query_row("SELECT COUNT(*) FROM media_fts", [], |r| r.get(0)).unwrap_or(0);
        let media = c.query_row("SELECT COUNT(*) FROM media", [], |r| r.get(0)).unwrap_or(0);
        (fts, media)
    }

    /// Borrows a pooled connection, opening a new one while the pool has spare capacity and
    /// waiting for a free one otherwise. Connections are returned on drop.
    pub(crate) fn acquire(&self) -> ConnGuard<'_> {
        let mut idle = self.pool.idle.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if let Some(conn) = idle.pop() {
                return ConnGuard { pool: &self.pool, conn: Some(conn) };
            }
            let can_open = {
                let mut live = self.pool.live.lock().unwrap_or_else(|e| e.into_inner());
                if *live < self.pool.max {
                    *live += 1;
                    true
                } else {
                    false
                }
            };
            if can_open {
                // Opening can fail (fd exhaustion, disk I/O errors). Roll the counter back and
                // fall through to waiting for an existing connection instead of panicking the
                // request task: a degraded pool must degrade, not crash handlers.
                match open_conn(&self.pool.path) {
                    Ok(conn) => {
                        drop(idle);
                        return ConnGuard { pool: &self.pool, conn: Some(conn) };
                    }
                    Err(e) => {
                        tracing::error!("打开 SQLite 连接失败，等待空闲连接: {e}");
                        let mut live = self.pool.live.lock().unwrap_or_else(|err| err.into_inner());
                        *live -= 1;
                    }
                }
            }
            idle = self.pool.cv.wait(idle).unwrap_or_else(|e| e.into_inner());
        }
    }
}

type MediaIndexRow = (i64, String, i64, i64, i64, bool, String, i64, i64);
type LastScan = (Option<String>, i64, i64, i64);

/// splitmix64 shared by the `st_rank(seed, id)` SQL function and the Rust `next_cursor` calculation.
fn rank_hash(seed: u64, id: u64) -> i64 {
    let mut x = id.wrapping_add(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    (x >> 1) as i64
}

/// Rust equivalent of SQL `st_rank(seed, id)`, used to build pagination cursors.
pub fn media_rank(seed: u32, id: i64) -> i64 {
    rank_hash(seed as u64, id as u64)
}

fn map_video(r: &rusqlite::Row) -> rusqlite::Result<VideoRow> {
    Ok(VideoRow {
        id: r.get(0)?,
        library_id: r.get(1)?,
        rel_path: r.get(2)?,
        folder: r.get(3)?,
        file_name: r.get(4)?,
        size: r.get(5)?,
        mtime: r.get(6)?,
        has_ass: r.get::<_, i64>(7)? != 0,
        thumb_ready: r.get::<_, i64>(8)? != 0,
        subs: r.get(9)?,
        vcodec: r.get(10)?,
        acodec: r.get(11)?,
        width: r.get(12)?,
        height: r.get(13)?,
        status: r.get(14)?,
    })
}

fn now() -> String { chrono::Utc::now().to_rfc3339() }

fn placeholders(n: usize) -> String {
    vec!["?"; n].join(",")
}

/// Escape LIKE wildcards (paired with `ESCAPE '\\'` in SQL).
fn escape_like(s: &str) -> String {
    s.replace('\\', "\\\\").replace('%', "\\%").replace('_', "\\_")
}
