//! SQLite storage layer: users, sessions, media index, likes, watch history, and scan records.
//!
//! The media index is persisted in SQLite and reused on startup without rescanning;
//! scanning is an explicit operation supporting incremental additions and removals.

use anyhow::Result;
use rusqlite::{params, params_from_iter, types::Value, Connection, OptionalExtension};
use serde::Serialize;
use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct Db {
    pool: Arc<Pool>,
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
        };
        db.migrate()?;
        Ok(db)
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
                drop(idle);
                let conn = open_conn(&self.pool.path).expect("打开 SQLite 连接失败");
                return ConnGuard { pool: &self.pool, conn: Some(conn) };
            }
            idle = self.pool.cv.wait(idle).unwrap_or_else(|e| e.into_inner());
        }
    }

    fn migrate(&self) -> Result<()> {
        let c = self.acquire();
        // Every schema change runs inside one transaction, so an interrupted upgrade rolls back
        // instead of leaving a half-applied schema behind.
        let tx = c.unchecked_transaction()?;
        tx.execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS users (
                id            INTEGER PRIMARY KEY AUTOINCREMENT,
                username      TEXT NOT NULL UNIQUE COLLATE NOCASE,
                password_hash TEXT NOT NULL,
                role          TEXT NOT NULL DEFAULT 'user' CHECK (role IN ('admin','user')),
                created_at    TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS sessions (
                token      TEXT PRIMARY KEY,
                user_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                created_at TEXT NOT NULL,
                expires_at TEXT NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_sessions_user ON sessions(user_id);
            CREATE INDEX IF NOT EXISTS idx_sessions_expires ON sessions(expires_at);

            -- 媒体索引：启动直接复用，不重扫
            CREATE TABLE IF NOT EXISTS media (
                id          INTEGER PRIMARY KEY AUTOINCREMENT,
                library_id  TEXT NOT NULL,
                rel_path    TEXT NOT NULL,
                folder      TEXT NOT NULL,
                file_name   TEXT NOT NULL,
                size        INTEGER NOT NULL,
                mtime       INTEGER NOT NULL,
                has_ass     INTEGER NOT NULL DEFAULT 0,
                thumb_ready INTEGER NOT NULL DEFAULT 0,
                missing     INTEGER NOT NULL DEFAULT 0,
                vcodec      TEXT NOT NULL DEFAULT '',
                acodec      TEXT NOT NULL DEFAULT '',
                width       INTEGER NOT NULL DEFAULT 0,
                height      INTEGER NOT NULL DEFAULT 0,
                probe_done  INTEGER NOT NULL DEFAULT 0,
                status      INTEGER NOT NULL DEFAULT 0,
                transcode_failed INTEGER NOT NULL DEFAULT 0,
                UNIQUE (library_id, rel_path)
            );
            CREATE INDEX IF NOT EXISTS idx_media_lib    ON media(library_id);
            CREATE INDEX IF NOT EXISTS idx_media_folder ON media(library_id, folder);
            CREATE INDEX IF NOT EXISTS idx_media_thumb  ON media(thumb_ready, missing);

            CREATE TABLE IF NOT EXISTS likes (
                user_id  INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                media_id INTEGER NOT NULL REFERENCES media(id) ON DELETE CASCADE,
                created_at TEXT NOT NULL,
                PRIMARY KEY (user_id, media_id)
            );

            CREATE TABLE IF NOT EXISTS views (
                user_id  INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                media_id INTEGER NOT NULL REFERENCES media(id) ON DELETE CASCADE,
                last_seen TEXT NOT NULL,
                PRIMARY KEY (user_id, media_id)
            );
            -- 收藏/历史按时间倒序展示，复合索引避免每次排序建临时 B-tree
            CREATE INDEX IF NOT EXISTS idx_likes_user_created ON likes(user_id, created_at DESC, media_id);
            CREATE INDEX IF NOT EXISTS idx_views_user_seen   ON views(user_id, last_seen DESC, media_id);

            CREATE TABLE IF NOT EXISTS scan_runs (
                id         INTEGER PRIMARY KEY AUTOINCREMENT,
                library_id TEXT NOT NULL,
                started_at TEXT NOT NULL,
                ended_at   TEXT,
                added      INTEGER NOT NULL DEFAULT 0,
                updated    INTEGER NOT NULL DEFAULT 0,
                removed    INTEGER NOT NULL DEFAULT 0,
                errors     INTEGER NOT NULL DEFAULT 0
            );

            CREATE TABLE IF NOT EXISTS settings (
                key   TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS user_prefs (
                user_id    INTEGER PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
                prefs      TEXT NOT NULL,
                updated_at TEXT NOT NULL
            );

            -- 断点续播：每用户每视频的播放进度（秒）
            CREATE TABLE IF NOT EXISTS progress (
                user_id    INTEGER NOT NULL REFERENCES users(id) ON DELETE CASCADE,
                media_id   INTEGER NOT NULL REFERENCES media(id) ON DELETE CASCADE,
                position   REAL NOT NULL DEFAULT 0,
                duration   REAL NOT NULL DEFAULT 0,
                updated_at TEXT NOT NULL,
                PRIMARY KEY (user_id, media_id)
            );
            "#,
        )?;
        // Migrations for existing databases: add columns introduced after the first release.
        let cols: Vec<String> = {
            let mut st = tx.prepare("PRAGMA table_info(media)")?;
            let rows = st.query_map([], |r| r.get::<_, String>(1))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        for (name, decl) in [
            ("subs", "TEXT NOT NULL DEFAULT ''"),
            ("vcodec", "TEXT NOT NULL DEFAULT ''"),
            ("acodec", "TEXT NOT NULL DEFAULT ''"),
            ("width", "INTEGER NOT NULL DEFAULT 0"),
            ("height", "INTEGER NOT NULL DEFAULT 0"),
            ("probe_done", "INTEGER NOT NULL DEFAULT 0"),
            ("status", "INTEGER NOT NULL DEFAULT 0"),
            ("transcode_failed", "INTEGER NOT NULL DEFAULT 0"),
            // Millisecond mtime (0 for rows indexed before this column existed: those fall back
            // to the whole-second `mtime` so they are not all treated as changed at once).
            ("mtime_ms", "INTEGER NOT NULL DEFAULT 0"),
            // Set when ffprobe fails outright (unreadable/corrupt file): keeps the row out of the
            // probe queue so a broken file cannot be re-probed on every scan forever.
            ("probe_failed", "INTEGER NOT NULL DEFAULT 0"),
        ] {
            if !cols.iter().any(|c| c == name) {
                tx.execute(&format!("ALTER TABLE media ADD COLUMN {name} {decl}"), [])?;
            }
        }
        // Created after the migration above so it also works on databases from earlier versions.
        tx.execute(
            "CREATE INDEX IF NOT EXISTS idx_media_status ON media(status, missing)",
            [],
        )?;
        // Covers the per-library published count used by the admin page and the feed.
        tx.execute(
            "CREATE INDEX IF NOT EXISTS idx_media_lib_ready ON media(library_id, status, missing)",
            [],
        )?;
        // Schema version: bump whenever the statements above gain a new step. A database written
        // by a newer build is rejected instead of being silently half-understood.
        const SCHEMA_VERSION: i64 = 2;
        let ver: i64 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if ver > SCHEMA_VERSION {
            anyhow::bail!("数据库由更新版本的程序创建（schema {ver} > {SCHEMA_VERSION}），请升级程序");
        }
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        tx.commit()?;
        Ok(())
    }

    // ---------- Users ----------
    pub fn user_count(&self) -> Result<i64> {
        let c = self.acquire();
        Ok(c.query_row("SELECT COUNT(*) FROM users", [], |r| r.get(0))?)
    }

    /// Insert a user whose role is derived atomically from the row count: the very
    /// first account becomes the administrator. Avoids the count-then-insert race.
    pub fn create_user_auto_role(&self, username: &str, password_hash: &str) -> Result<(i64, String)> {
        let c = self.acquire();
        c.execute(
            "INSERT INTO users (username, password_hash, role, created_at)
             VALUES (?1, ?2, CASE WHEN (SELECT COUNT(*) FROM users) = 0 THEN 'admin' ELSE 'user' END, ?3)",
            params![username, password_hash, now()],
        )?;
        let id = c.last_insert_rowid();
        let role: String = c.query_row("SELECT role FROM users WHERE id = ?1", params![id], |r| r.get(0))?;
        Ok((id, role))
    }

    pub fn create_user(&self, username: &str, password_hash: &str, role: &str) -> Result<i64> {
        let c = self.acquire();
        c.execute(
            "INSERT INTO users (username, password_hash, role, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![username, password_hash, role, now()],
        )?;
        Ok(c.last_insert_rowid())
    }

    pub fn find_user_by_name(&self, username: &str) -> Result<Option<(User, String)>> {
        let c = self.acquire();
        let row = c
            .query_row(
                "SELECT id, username, role, created_at, password_hash FROM users WHERE username = ?1",
                params![username],
                |r| {
                    Ok((
                        User { id: r.get(0)?, username: r.get(1)?, role: r.get(2)?, created_at: r.get(3)? },
                        r.get::<_, String>(4)?,
                    ))
                },
            )
            .optional()?;
        Ok(row)
    }

    pub fn find_user_by_id(&self, id: i64) -> Result<Option<User>> {
        let c = self.acquire();
        let row = c
            .query_row(
                "SELECT id, username, role, created_at FROM users WHERE id = ?1",
                params![id],
                |r| Ok(User { id: r.get(0)?, username: r.get(1)?, role: r.get(2)?, created_at: r.get(3)? }),
            )
            .optional()?;
        Ok(row)
    }

    pub fn list_users(&self) -> Result<Vec<User>> {
        let c = self.acquire();
        let mut st = c.prepare("SELECT id, username, role, created_at FROM users ORDER BY id")?;
        let rows = st
            .query_map([], |r| Ok(User { id: r.get(0)?, username: r.get(1)?, role: r.get(2)?, created_at: r.get(3)? }))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn set_user_role(&self, id: i64, role: &str) -> Result<()> {
        let c = self.acquire();
        c.execute("UPDATE users SET role = ?1 WHERE id = ?2", params![role, id])?;
        Ok(())
    }

    pub fn set_user_password(&self, id: i64, password_hash: &str) -> Result<()> {
        let c = self.acquire();
        c.execute("UPDATE users SET password_hash = ?1 WHERE id = ?2", params![password_hash, id])?;
        Ok(())
    }

    pub fn delete_user_sessions(&self, user_id: i64) -> Result<usize> {
        let c = self.acquire();
        let n = c.execute("DELETE FROM sessions WHERE user_id = ?1", params![user_id])?;
        Ok(n)
    }

    pub fn delete_library_media(&self, library_id: &str) -> Result<usize> {
        let c = self.acquire();
        let n = c.execute("DELETE FROM media WHERE library_id = ?1", params![library_id])?;
        Ok(n)
    }

    pub fn delete_user(&self, id: i64) -> Result<()> {
        let c = self.acquire();
        c.execute("DELETE FROM users WHERE id = ?1", params![id])?;
        Ok(())
    }

    // ---------- Sessions ----------
    pub fn create_session(&self, token: &str, user_id: i64, ttl_days: i64) -> Result<()> {
        let c = self.acquire();
        let exp = chrono::Utc::now() + chrono::Duration::days(ttl_days);
        c.execute(
            "INSERT INTO sessions (token, user_id, created_at, expires_at) VALUES (?1, ?2, ?3, ?4)",
            params![token, user_id, now(), exp.to_rfc3339()],
        )?;
        Ok(())
    }

    pub fn user_for_session(&self, token: &str) -> Result<Option<User>> {
        let c = self.acquire();
        let row = c
            .query_row(
                "SELECT u.id, u.username, u.role, u.created_at
                 FROM sessions s JOIN users u ON u.id = s.user_id
                 WHERE s.token = ?1 AND s.expires_at > ?2",
                params![token, now()],
                |r| Ok(User { id: r.get(0)?, username: r.get(1)?, role: r.get(2)?, created_at: r.get(3)? }),
            )
            .optional()?;
        Ok(row)
    }

    pub fn delete_session(&self, token: &str) -> Result<()> {
        let c = self.acquire();
        c.execute("DELETE FROM sessions WHERE token = ?1", params![token])?;
        Ok(())
    }

    /// Delete all sessions for a user except the retained token (used after a password change).
    pub fn delete_other_sessions(&self, user_id: i64, keep_token: &str) -> Result<usize> {
        let c = self.acquire();
        let n = c.execute(
            "DELETE FROM sessions WHERE user_id = ?1 AND token <> ?2",
            params![user_id, keep_token],
        )?;
        Ok(n)
    }

    /// Cheap readiness probe used by /healthz.
    pub fn ping(&self) -> bool {
        let c = self.acquire();
        c.query_row("SELECT 1", [], |r| r.get::<_, i64>(0)).is_ok()
    }

    /// Flush the WAL into the main database file; called when the server shuts down so
    /// the `-wal` file does not keep growing between restarts.
    pub fn checkpoint(&self) {
        let c = self.acquire();
        if let Err(e) = c.execute_batch("PRAGMA wal_checkpoint(TRUNCATE);") {
            tracing::warn!("WAL checkpoint 失败: {e}");
        }
    }

    /// Remove expired sessions (called at startup).
    pub fn cleanup_expired_sessions(&self) -> Result<usize> {
        let c = self.acquire();
        let n = c.execute("DELETE FROM sessions WHERE expires_at <= ?1", params![now()])?;
        Ok(n)
    }

    // ---------- Media index ----------
    pub fn media_count(&self, library_id: &str) -> Result<i64> {
        let c = self.acquire();
        Ok(c.query_row(
            "SELECT COUNT(*) FROM media WHERE library_id = ?1 AND missing = 0 AND status = 0",
            params![library_id],
            |r| r.get(0),
        )?)
    }

    /// Published video count across every library (used by the admin status endpoint).
    pub fn media_count_all(&self) -> Result<i64> {
        let c = self.acquire();
        Ok(c.query_row(
            "SELECT COUNT(*) FROM media WHERE missing = 0 AND status = 0",
            [],
            |r| r.get(0),
        )?)
    }

    /// Counts of rows that need attention: probe failures, transcode failures, missing files and
    /// rows still waiting in the pipeline. Drives the admin "问题文件" panel.
    pub fn problem_counts(&self) -> Result<(i64, i64, i64, i64)> {
        let c = self.acquire();
        let mut st = c.prepare(
            "SELECT
                SUM(probe_failed = 1 AND missing = 0),
                SUM(transcode_failed = 1 AND missing = 0),
                SUM(missing = 1),
                SUM(status = 1 AND missing = 0 AND transcode_failed = 0)
             FROM media",
        )?;
        let row = st.query_row([], |r| {
            Ok((
                r.get::<_, Option<i64>>(0)?.unwrap_or(0),
                r.get::<_, Option<i64>>(1)?.unwrap_or(0),
                r.get::<_, Option<i64>>(2)?.unwrap_or(0),
                r.get::<_, Option<i64>>(3)?.unwrap_or(0),
            ))
        })?;
        Ok(row)
    }

    /// Rows behind one problem kind (`probe` | `transcode` | `missing` | `pending`), newest first.
    pub fn problem_rows(&self, kind: &str, limit: i64, offset: i64) -> Result<Vec<ProblemRow>> {
        let filter = match kind {
            "probe" => "probe_failed = 1 AND missing = 0",
            "transcode" => "transcode_failed = 1 AND missing = 0",
            "missing" => "missing = 1",
            "pending" => "status = 1 AND missing = 0 AND transcode_failed = 0",
            _ => "0",
        };
        let c = self.acquire();
        let mut st = c.prepare(&format!(
            "SELECT id, library_id, folder, file_name, mtime FROM media WHERE {filter} ORDER BY id DESC LIMIT ?1 OFFSET ?2"
        ))?;
        let rows = st
            .query_map(params![limit, offset], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// All known entries in a library (used by scanning to detect additions, changes, and removals).
    /// Returns (id, rel_path, size, mtime, missing, has_ass, subs).
    pub fn media_index(&self, library_id: &str) -> Result<Vec<MediaIndexRow>> {
        let c = self.acquire();
        let mut st = c.prepare(
            "SELECT id, rel_path, size, mtime, missing, has_ass, subs, status, mtime_ms
             FROM media WHERE library_id = ?1",
        )?;
        let rows = st
            .query_map(params![library_id], |r| {
                Ok((
                    r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?, r.get(5)?, r.get(6)?,
                    r.get(7)?, r.get(8)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// `(id, folder, rel_path)` for every media row of a library. Used to clean up generated files
    /// (covers, transcoded copies) before a library is removed or its root path changes.
    pub fn library_media_paths(&self, library_id: &str) -> Result<Vec<(i64, String, String)>> {
        let c = self.acquire();
        let mut st =
            c.prepare("SELECT id, folder, rel_path FROM media WHERE library_id = ?1")?;
        let rows = st
            .query_map(params![library_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn upsert_media(
        &self,
        library_id: &str,
        rel_path: &str,
        folder: &str,
        file_name: &str,
        size: i64,
        mtime: i64,
        mtime_ms: i64,
        has_ass: bool,
        subs: &str,
    ) -> Result<i64> {
        let c = self.acquire();
        // Entries start hidden (pending): they are only published after the mandatory pipeline
        // (probe -> transcode if needed -> cover) finishes.
        c.execute(
            "INSERT INTO media (library_id, rel_path, folder, file_name, size, mtime, mtime_ms, has_ass, subs, thumb_ready, missing, status)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, 0, 0, ?10)
             ON CONFLICT(library_id, rel_path) DO UPDATE SET
                size = excluded.size,
                mtime = excluded.mtime,
                mtime_ms = excluded.mtime_ms,
                has_ass = excluded.has_ass,
                subs = excluded.subs,
                missing = 0,
                probe_done = CASE WHEN media.status = 2 THEN media.probe_done
                                  WHEN media.size = excluded.size AND media.mtime = excluded.mtime
                                       AND (media.mtime_ms = excluded.mtime_ms OR media.mtime_ms = 0)
                                  THEN media.probe_done ELSE 0 END,
                vcodec = CASE WHEN media.status = 2 THEN media.vcodec WHEN media.size = excluded.size AND media.mtime = excluded.mtime
                                   AND (media.mtime_ms = excluded.mtime_ms OR media.mtime_ms = 0)
                              THEN media.vcodec ELSE '' END,
                acodec = CASE WHEN media.status = 2 THEN media.acodec WHEN media.size = excluded.size AND media.mtime = excluded.mtime
                                   AND (media.mtime_ms = excluded.mtime_ms OR media.mtime_ms = 0)
                              THEN media.acodec ELSE '' END,
                width  = CASE WHEN media.status = 2 THEN media.width WHEN media.size = excluded.size AND media.mtime = excluded.mtime
                                   AND (media.mtime_ms = excluded.mtime_ms OR media.mtime_ms = 0)
                              THEN media.width ELSE 0 END,
                height = CASE WHEN media.status = 2 THEN media.height WHEN media.size = excluded.size AND media.mtime = excluded.mtime
                                   AND (media.mtime_ms = excluded.mtime_ms OR media.mtime_ms = 0)
                              THEN media.height ELSE 0 END,
                thumb_ready = CASE WHEN media.status = 2 THEN media.thumb_ready WHEN media.size = excluded.size AND media.mtime = excluded.mtime
                                        AND (media.mtime_ms = excluded.mtime_ms OR media.mtime_ms = 0)
                                   THEN media.thumb_ready ELSE 0 END,
                status = CASE WHEN media.status = 2 THEN 2 WHEN media.size = excluded.size AND media.mtime = excluded.mtime
                                   AND (media.mtime_ms = excluded.mtime_ms OR media.mtime_ms = 0)
                              THEN media.status ELSE excluded.status END,
                transcode_failed = CASE WHEN media.status = 2 THEN media.transcode_failed WHEN media.size = excluded.size AND media.mtime = excluded.mtime
                                             AND (media.mtime_ms = excluded.mtime_ms OR media.mtime_ms = 0)
                                        THEN media.transcode_failed ELSE 0 END",
            params![library_id, rel_path, folder, file_name, size, mtime, mtime_ms, has_ass as i64, subs, STATUS_PENDING],
        )?;
        Ok(c.query_row(
            "SELECT id FROM media WHERE library_id = ?1 AND rel_path = ?2",
            params![library_id, rel_path],
            |r| r.get(0),
        )?)
    }

    pub fn mark_missing(&self, ids: &[i64]) -> Result<usize> {
        let c = self.acquire();
        let tx = c.unchecked_transaction()?;
        for id in ids {
            tx.execute("UPDATE media SET missing = 1 WHERE id = ?1", params![id])?;
        }
        tx.commit()?;
        Ok(ids.len())
    }

    pub fn unmark_missing(&self, id: i64) -> Result<()> {
        let c = self.acquire();
        c.execute("UPDATE media SET missing = 0 WHERE id = ?1", params![id])?;
        Ok(())
    }

    pub fn set_thumb_ready(&self, id: i64) -> Result<()> {
        let c = self.acquire();
        c.execute("UPDATE media SET thumb_ready = 1 WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Marks a video for thumbnail regeneration after its content changed.
    pub fn reset_thumb(&self, id: i64) -> Result<()> {
        let c = self.acquire();
        c.execute("UPDATE media SET thumb_ready = 0 WHERE id = ?1", params![id])?;
        Ok(())
    }

    /// Entries that still need a codec probe (new or changed files).
    pub fn pending_probes(&self, library_id: &str) -> Result<Vec<(i64, String)>> {
        let c = self.acquire();
        let mut st = c.prepare(
            "SELECT id, rel_path FROM media
             WHERE library_id = ?1 AND missing = 0 AND probe_done = 0 AND probe_failed = 0
             ORDER BY id",
        )?;
        let rows = st
            .query_map(params![library_id], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Stores the probe result; empty codecs mean probing failed or the file has no such stream.
    pub fn set_probe(&self, id: i64, vcodec: &str, acodec: &str, width: i64, height: i64) -> Result<()> {
        let c = self.acquire();
        c.execute(
            "UPDATE media SET vcodec = ?2, acodec = ?3, width = ?4, height = ?5, probe_done = 1, \
             probe_failed = 0 WHERE id = ?1",
            params![id, vcodec, acodec, width, height],
        )?;
        Ok(())
    }

    /// Marks a row whose probe failed permanently, so later scans skip it instead of retrying
    /// (and re-failing) on every pass. Cleared by a manual "重新扫描" or a successful probe.
    pub fn set_probe_failed(&self, id: i64, failed: bool) -> Result<()> {
        let c = self.acquire();
        c.execute(
            "UPDATE media SET probe_failed = ?2, probe_done = 1 WHERE id = ?1",
            params![id, failed as i64],
        )?;
        Ok(())
    }

    /// Re-arms probe failures so the next scan retries them (manual scan only).
    pub fn reset_probe_failures(&self) -> Result<usize> {
        let c = self.acquire();
        Ok(c.execute("UPDATE media SET probe_failed = 0, probe_done = 0 WHERE probe_failed = 1", [])?)
    }

    /// Sets the index state (see STATUS_*).
    pub fn set_status(&self, id: i64, status: i64) -> Result<()> {
        let c = self.acquire();
        c.execute("UPDATE media SET status = ?2 WHERE id = ?1", params![id, status])?;
        Ok(())
    }

    /// Marks the cover as ready and publishes the entry in one statement, so a failure can never
    /// leave a row with `thumb_ready = 1` but still hidden (it would never be picked up again).
    pub fn mark_published(&self, id: i64) -> Result<()> {
        let c = self.acquire();
        c.execute(
            "UPDATE media SET thumb_ready = 1, status = ?2, transcode_failed = 0 WHERE id = ?1",
            params![id, STATUS_READY],
        )?;
        Ok(())
    }

    /// (pending, failed) counts for the administration page.
    pub fn transcode_counts(&self) -> Result<(i64, i64)> {
        let c = self.acquire();
        let pending: i64 = c.query_row(
            "SELECT COUNT(*) FROM media WHERE status = ?1 AND missing = 0 AND transcode_failed = 0",
            params![STATUS_PENDING],
            |r| r.get(0),
        )?;
        let failed: i64 = c.query_row(
            "SELECT COUNT(*) FROM media WHERE status = ?1 AND missing = 0 AND transcode_failed = 1",
            params![STATUS_PENDING],
            |r| r.get(0),
        )?;
        Ok((pending, failed))
    }

    pub fn set_transcode_failed(&self, id: i64, failed: bool) -> Result<()> {
        let c = self.acquire();
        c.execute(
            "UPDATE media SET transcode_failed = ?2 WHERE id = ?1",
            params![id, failed as i64],
        )?;
        Ok(())
    }

    /// Clears failure marks so a manual scan retries previously failed conversions.
    pub fn reset_transcode_failures(&self) -> Result<usize> {
        let c = self.acquire();
        Ok(c.execute(
            "UPDATE media SET transcode_failed = 0 WHERE status = ?1 AND transcode_failed = 1",
            params![STATUS_PENDING],
        )?)
    }

    /// Rewrites a row after a successful transcode (the file is now a playable H.264/AAC MP4).
    /// The row stays hidden (pending) until the cover stage publishes it.
    /// Subtitle/danmaku tracks are left untouched: the sidecars still sit next to the video (and
    /// `subs::collect_subs` matches them across the `.transcoded` suffix), so clearing them here
    /// would make danmaku vanish for every converted video.
    #[allow(clippy::too_many_arguments)]
    pub fn finish_transcode(
        &self,
        id: i64,
        rel_path: &str,
        folder: &str,
        file_name: &str,
        size: i64,
        mtime: i64,
        width: i64,
        height: i64,
    ) -> Result<()> {
        let c = self.acquire();
        c.execute(
            "UPDATE media SET rel_path = ?2, folder = ?3, file_name = ?4, size = ?5, mtime = ?6,
                    mtime_ms = 0, width = ?7, height = ?8, vcodec = 'h264', acodec = 'aac', probe_done = 1,
                    status = ?9, transcode_failed = 0, thumb_ready = 0,
                    missing = 0
             WHERE id = ?1",
            params![id, rel_path, folder, file_name, size, mtime, width, height, STATUS_PENDING],
        )?;
        Ok(())
    }

    /// Pending entries that are ready for the transcode stage (probed, previous attempt not failed).
    pub fn pending_transcode_rows(&self) -> Result<Vec<VideoRow>> {
        let c = self.acquire();
        let mut st = c.prepare(
            "SELECT id, library_id, rel_path, folder, file_name, size, mtime, has_ass, thumb_ready, subs, vcodec, acodec, width, height, status
             FROM media
             WHERE missing = 0 AND status = ?1 AND probe_done = 1 AND transcode_failed = 0
             ORDER BY id ASC",
        )?;
        let rows = st
            .query_map(params![STATUS_PENDING], map_video)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Entries that need a cover before publication, plus ready entries missing a cover.
    pub fn cover_candidates(&self) -> Result<Vec<VideoRow>> {
        let c = self.acquire();
        let mut st = c.prepare(
            "SELECT id, library_id, rel_path, folder, file_name, size, mtime, has_ass, thumb_ready, subs, vcodec, acodec, width, height, status
             FROM media
             WHERE missing = 0 AND thumb_ready = 0 AND probe_done = 1 AND status IN (0, 1)
             ORDER BY id ASC",
        )?;
        let rows = st
            .query_map([], map_video)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Number of entries hidden and still waiting for the pipeline.
    pub fn pending_pipeline_count(&self) -> Result<i64> {
        let c = self.acquire();
        let count = c.query_row(
            "SELECT COUNT(*) FROM media WHERE status = ?1 AND missing = 0",
            params![STATUS_PENDING],
            |r| r.get(0),
        )?;
        Ok(count)
    }

    /// Number of entries still waiting for a cover. A plain COUNT so the admin progress poller
    /// does not materialise (and parse the subs JSON of) every pending row just to measure length.
    pub fn cover_candidate_count(&self) -> Result<i64> {
        let c = self.acquire();
        let count = c.query_row(
            "SELECT COUNT(*) FROM media
             WHERE missing = 0 AND thumb_ready = 0 AND probe_done = 1 AND status IN (0, 1)",
            [],
            |r| r.get(0),
        )?;
        Ok(count)
    }

    pub fn get_media(&self, id: i64) -> Result<Option<VideoRow>> {
        let c = self.acquire();
        let row = c
            .query_row(
                "SELECT id, library_id, rel_path, folder, file_name, size, mtime, has_ass, thumb_ready, subs, vcodec, acodec, width, height, status
                 FROM media WHERE id = ?1 AND missing = 0",
                params![id],
                map_video,
            )
            .optional()?;
        Ok(row)
    }

    /// Paged feed/listing query: folder filter, seeded deterministic shuffle order, LIMIT/OFFSET.
    /// Executed entirely in SQLite without loading the full library into Rust memory.
    ///
    /// - `folder`: `None` = all folders; `Some("")` = files directly in the library root;
    ///   `Some("x")` = x and its subdirectories.
    /// - `seed`: page order is stable for a given seed and varies across seeds.
    ///
    /// Sort key `st_rank(seed, id)` (splitmix64 scalar function registered in `open`): stable for a
    /// given seed and pseudo-random across seeds; ties are broken by id so pagination is complete and duplicate-free.
    pub fn feed_page(
        &self,
        library_ids: &[String],
        folder: Option<&str>,
        seed: u32,
        limit: usize,
        offset: usize,
    ) -> Result<Vec<VideoRow>> {
        self.feed_rows(library_ids, folder, seed, limit, offset, None)
    }

    /// Cursor pagination: continue after `after = (rank, id)` under the same seed, stable even when data changes.
    pub fn feed_page_after(
        &self,
        library_ids: &[String],
        folder: Option<&str>,
        seed: u32,
        limit: usize,
        after: (i64, i64),
    ) -> Result<Vec<VideoRow>> {
        self.feed_rows(library_ids, folder, seed, limit, 0, Some(after))
    }

    fn feed_rows(
        &self,
        library_ids: &[String],
        folder: Option<&str>,
        seed: u32,
        limit: usize,
        offset: usize,
        after: Option<(i64, i64)>,
    ) -> Result<Vec<VideoRow>> {
        if library_ids.is_empty() {
            return Ok(vec![]);
        }
        let lib_ph = placeholders(library_ids.len());
        let mut sql = format!(
            "SELECT id, library_id, rel_path, folder, file_name, size, mtime, has_ass, thumb_ready, subs, vcodec, acodec, width, height, status
             FROM media WHERE missing = 0 AND status = 0 AND library_id IN ({lib_ph})"
        );
        let mut vals: Vec<Value> = library_ids.iter().cloned().map(Value::from).collect();
        if let Some(folder) = folder {
            if folder.is_empty() {
                sql.push_str(" AND folder = ''");
            } else {
                let prefix = format!("{folder}/");
                sql.push_str(" AND (folder = ? OR substr(folder, 1, ?) = ?)");
                vals.push(Value::from(folder.to_string()));
                vals.push(Value::from(prefix.chars().count() as i64));
                vals.push(Value::from(prefix));
            }
        }
        if let Some((last_rank, last_id)) = after {
            sql.push_str(" AND (st_rank(?, id) > ? OR (st_rank(?, id) = ? AND id > ?))");
            vals.push((seed as i64).into());
            vals.push(last_rank.into());
            vals.push((seed as i64).into());
            vals.push(last_rank.into());
            vals.push(last_id.into());
        }
        sql.push_str(" ORDER BY st_rank(?, id) ASC, id ASC LIMIT ? OFFSET ?");
        vals.push((seed as i64).into());
        vals.push((limit as i64).into());
        vals.push((offset as i64).into());
        let c = self.acquire();
        let mut st = c.prepare(&sql)?;
        let rows = st
            .query_map(params_from_iter(vals.iter()), map_video)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Search pagination: title or folder contains the query, or the library name matches (`name_hit_libs`
    /// resolved by the caller). Returns (rows on this page, total matches).
    pub fn search_page(
        &self,
        library_ids: &[String],
        name_hit_libs: &[String],
        needle: &str,
        limit: usize,
        offset: usize,
    ) -> Result<(Vec<VideoRow>, i64)> {
        if library_ids.is_empty() {
            return Ok((vec![], 0));
        }
        let lib_ph = placeholders(library_ids.len());
        let mut cond = format!(
            "missing = 0 AND status = 0 AND library_id IN ({lib_ph})
             AND (file_name LIKE ? ESCAPE '\\' OR folder LIKE ? ESCAPE '\\'"
        );
        let mut vals: Vec<Value> = library_ids.iter().cloned().map(Value::from).collect();
        let pat = format!("%{}%", escape_like(needle));
        vals.push(pat.clone().into());
        vals.push(pat.into());
        let hit_libs: Vec<&String> = name_hit_libs.iter().filter(|id| library_ids.contains(id)).collect();
        if !hit_libs.is_empty() {
            cond.push_str(&format!(" OR library_id IN ({})", placeholders(hit_libs.len())));
            for id in &hit_libs {
                vals.push((*id).clone().into());
            }
        }
        cond.push(')');
        let c = self.acquire();
        // A single scan: COUNT(*) OVER() yields the total alongside the page instead of a second
        // full-table COUNT pass. The LIKE '%needle%' predicate cannot use an index anyway.
        let sql = format!(
            "SELECT id, library_id, rel_path, folder, file_name, size, mtime, has_ass, thumb_ready,
                    subs, vcodec, acodec, width, height, status, COUNT(*) OVER() AS total
             FROM media WHERE {cond} ORDER BY mtime DESC, id DESC LIMIT ? OFFSET ?"
        );
        let mut page_vals = vals.clone();
        page_vals.push((limit as i64).into());
        page_vals.push((offset as i64).into());
        let mut st = c.prepare(&sql)?;
        let mut rows: Vec<(VideoRow, i64)> = Vec::new();
        let mut qr = st.query(params_from_iter(page_vals.iter()))?;
        while let Some(row) = qr.next()? {
            rows.push((map_video(row)?, row.get::<_, i64>(15)?));
        }
        let total = match rows.first() {
            Some((_, n)) => *n,
            // Empty page past the end: the window total is unavailable, so count once (rare path).
            None if offset > 0 => c.query_row(
                &format!("SELECT COUNT(*) FROM media WHERE {cond}"),
                params_from_iter(vals.iter()),
                |r| r.get(0),
            )?,
            None => 0,
        };
        Ok((rows.into_iter().map(|(v, _)| v).collect(), total))
    }

    /// Folder aggregation: (library_id, folder) -> direct video count in that folder (SQL GROUP BY).
    pub fn folder_counts(&self, library_ids: &[String]) -> Result<Vec<(String, String, i64)>> {
        if library_ids.is_empty() {
            return Ok(vec![]);
        }
        let lib_ph = placeholders(library_ids.len());
        let sql = format!(
            "SELECT library_id, folder, COUNT(*) FROM media
             WHERE missing = 0 AND status = 0 AND library_id IN ({lib_ph})
             GROUP BY library_id, folder"
        );
        let c = self.acquire();
        let mut st = c.prepare(&sql)?;
        let args: Vec<&dyn rusqlite::ToSql> = library_ids.iter().map(|s| s as &dyn rusqlite::ToSql).collect();
        let rows = st
            .query_map(args.as_slice(), |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    /// Watch history count (visible libraries only).
    pub fn view_count(&self, user_id: i64, library_ids: &[String]) -> Result<i64> {
        if library_ids.is_empty() {
            return Ok(0);
        }
        let c = self.acquire();
        let placeholders = placeholders(library_ids.len());
        let sql = format!(
            "SELECT COUNT(*) FROM views v JOIN media m ON m.id = v.media_id
             WHERE v.user_id = ?1 AND m.missing = 0 AND m.status = 0 AND m.library_id IN ({placeholders})"
        );
        let mut st = c.prepare(&sql)?;
        let mut args: Vec<&dyn rusqlite::ToSql> = vec![&user_id];
        for id in library_ids {
            args.push(id);
        }
        let n: i64 = st.query_row(args.as_slice(), |r| r.get(0))?;
        Ok(n)
    }

    pub fn toggle_like(&self, user_id: i64, media_id: i64) -> Result<bool> {
        let c = self.acquire();
        let existing: Option<i64> = c
            .query_row("SELECT 1 FROM likes WHERE user_id = ?1 AND media_id = ?2", params![user_id, media_id], |r| r.get(0))
            .optional()?;
        if existing.is_some() {
            c.execute("DELETE FROM likes WHERE user_id = ?1 AND media_id = ?2", params![user_id, media_id])?;
            Ok(false)
        } else {
            c.execute(
                "INSERT INTO likes (user_id, media_id, created_at) VALUES (?1, ?2, ?3)",
                params![user_id, media_id, now()],
            )?;
            Ok(true)
        }
    }

    pub fn record_view(&self, user_id: i64, media_id: i64) -> Result<()> {
        let c = self.acquire();
        c.execute(
            "INSERT INTO views (user_id, media_id, last_seen) VALUES (?1, ?2, ?3)
             ON CONFLICT(user_id, media_id) DO UPDATE SET last_seen = excluded.last_seen",
            params![user_id, media_id, now()],
        )?;
        Ok(())
    }

    // ---------- Resume positions ----------
    pub fn set_progress(&self, user_id: i64, media_id: i64, position: f64, duration: f64) -> Result<()> {
        let c = self.acquire();
        c.execute(
            "INSERT INTO progress (user_id, media_id, position, duration, updated_at) VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT(user_id, media_id) DO UPDATE SET
                position = excluded.position,
                duration = excluded.duration,
                updated_at = excluded.updated_at",
            params![user_id, media_id, position, duration, now()],
        )?;
        Ok(())
    }

    /// Remove a resume position (restart from beginning, finished, or account change).
    pub fn delete_progress(&self, user_id: i64, media_id: i64) -> Result<()> {
        let c = self.acquire();
        c.execute(
            "DELETE FROM progress WHERE user_id = ?1 AND media_id = ?2",
            params![user_id, media_id],
        )?;
        Ok(())
    }

    /// Batch progress lookup: media id -> (position, duration).
    pub fn progress_map(&self, user_id: i64, ids: &[i64]) -> Result<HashMap<i64, (f64, f64)>> {
        let mut out = HashMap::new();
        if ids.is_empty() {
            return Ok(out);
        }
        let c = self.acquire();
        let ph = placeholders(ids.len());
        let sql = format!(
            "SELECT media_id, position, duration FROM progress WHERE user_id = ?1 AND media_id IN ({ph})"
        );
        let mut st = c.prepare(&sql)?;
        let mut args: Vec<&dyn rusqlite::ToSql> = vec![&user_id];
        for id in ids {
            args.push(id);
        }
        let rows = st
            .query_map(args.as_slice(), |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?, r.get::<_, f64>(2)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        for (id, position, duration) in rows {
            out.insert(id, (position, duration));
        }
        Ok(out)
    }

    // ---------- Paginated queries ----------
    pub fn liked_media_page(&self, user_id: i64, library_ids: &[String], limit: usize, offset: usize) -> Result<Vec<VideoRow>> {
        if library_ids.is_empty() {
            return Ok(vec![]);
        }
        let c = self.acquire();
        let placeholders = placeholders(library_ids.len());
        let sql = format!(
            "SELECT m.id, m.library_id, m.rel_path, m.folder, m.file_name, m.size, m.mtime, m.has_ass, m.thumb_ready, m.subs, m.vcodec, m.acodec, m.width, m.height, m.status
             FROM likes l JOIN media m ON m.id = l.media_id
             WHERE l.user_id = ?1 AND m.missing = 0 AND m.status = 0 AND m.library_id IN ({placeholders})
             ORDER BY l.created_at DESC LIMIT ?{} OFFSET ?{}",
            library_ids.len() + 2,
            library_ids.len() + 3
        );
        let mut st = c.prepare(&sql)?;
        let mut args: Vec<&dyn rusqlite::ToSql> = vec![&user_id];
        for id in library_ids {
            args.push(id);
        }
        let lim = limit as i64;
        let off = offset as i64;
        args.push(&lim);
        args.push(&off);
        let rows = st.query_map(args.as_slice(), map_video)?.collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn liked_count(&self, user_id: i64, library_ids: &[String]) -> Result<i64> {
        if library_ids.is_empty() {
            return Ok(0);
        }
        let c = self.acquire();
        let placeholders = placeholders(library_ids.len());
        let sql = format!(
            "SELECT COUNT(*) FROM likes l JOIN media m ON m.id = l.media_id
             WHERE l.user_id = ?1 AND m.missing = 0 AND m.status = 0 AND m.library_id IN ({placeholders})"
        );
        let mut st = c.prepare(&sql)?;
        let mut args: Vec<&dyn rusqlite::ToSql> = vec![&user_id];
        for id in library_ids {
            args.push(id);
        }
        let n: i64 = st.query_row(args.as_slice(), |r| r.get(0))?;
        Ok(n)
    }

    pub fn viewed_media_page(
        &self,
        user_id: i64,
        library_ids: &[String],
        limit: usize,
        offset: usize,
    ) -> Result<Vec<(VideoRow, String)>> {
        if library_ids.is_empty() {
            return Ok(vec![]);
        }
        let c = self.acquire();
        let placeholders = placeholders(library_ids.len());
        let sql = format!(
            "SELECT m.id, m.library_id, m.rel_path, m.folder, m.file_name, m.size, m.mtime, m.has_ass, m.thumb_ready, m.subs, m.vcodec, m.acodec, m.width, m.height, m.status, v.last_seen
             FROM views v JOIN media m ON m.id = v.media_id
             WHERE v.user_id = ?1 AND m.missing = 0 AND m.status = 0 AND m.library_id IN ({placeholders})
             ORDER BY v.last_seen DESC LIMIT ?{} OFFSET ?{}",
            library_ids.len() + 2,
            library_ids.len() + 3
        );
        let mut st = c.prepare(&sql)?;
        let mut args: Vec<&dyn rusqlite::ToSql> = vec![&user_id];
        for id in library_ids {
            args.push(id);
        }
        let lim = limit as i64;
        let off = offset as i64;
        args.push(&lim);
        args.push(&off);
        let rows = st
            .query_map(args.as_slice(), |r| {
                let v = map_video(r)?;
                let ts: String = r.get(15)?;
                Ok((v, ts))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn delete_likes(&self, user_id: i64, ids: &[i64]) -> Result<usize> {
        if ids.is_empty() {
            return Ok(0);
        }
        let c = self.acquire();
        let placeholders = vec!["?"; ids.len()].join(",");
        let sql = format!("DELETE FROM likes WHERE user_id = ?1 AND media_id IN ({placeholders})");
        let mut args: Vec<&dyn rusqlite::ToSql> = vec![&user_id];
        for id in ids {
            args.push(id);
        }
        Ok(c.execute(&sql, args.as_slice())?)
    }

    pub fn delete_views(&self, user_id: i64, ids: &[i64]) -> Result<usize> {
        if ids.is_empty() {
            return Ok(0);
        }
        let c = self.acquire();
        let placeholders = vec!["?"; ids.len()].join(",");
        let sql = format!("DELETE FROM views WHERE user_id = ?1 AND media_id IN ({placeholders})");
        let mut args: Vec<&dyn rusqlite::ToSql> = vec![&user_id];
        for id in ids {
            args.push(id);
        }
        Ok(c.execute(&sql, args.as_slice())?)
    }

    // ---------- Settings and user preferences ----------
    pub fn get_setting(&self, key: &str) -> Result<Option<String>> {
        let c = self.acquire();
        let row = c
            .query_row("SELECT value FROM settings WHERE key = ?1", params![key], |r| r.get(0))
            .optional()?;
        Ok(row)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<()> {
        let c = self.acquire();
        c.execute(
            "INSERT INTO settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn get_user_prefs(&self, user_id: i64) -> Result<Option<String>> {
        let c = self.acquire();
        let row = c
            .query_row("SELECT prefs FROM user_prefs WHERE user_id = ?1", params![user_id], |r| r.get(0))
            .optional()?;
        Ok(row)
    }

    pub fn set_user_prefs(&self, user_id: i64, prefs: &str) -> Result<()> {
        let c = self.acquire();
        c.execute(
            "INSERT INTO user_prefs (user_id, prefs, updated_at) VALUES (?1, ?2, ?3)
             ON CONFLICT(user_id) DO UPDATE SET prefs = excluded.prefs, updated_at = excluded.updated_at",
            params![user_id, prefs, now()],
        )?;
        Ok(())
    }

    // ---------- Scan records ----------
    pub fn start_scan(&self, library_id: &str) -> Result<i64> {
        let c = self.acquire();
        c.execute(
            "INSERT INTO scan_runs (library_id, started_at) VALUES (?1, ?2)",
            params![library_id, now()],
        )?;
        Ok(c.last_insert_rowid())
    }

    pub fn finish_scan(&self, run: i64, added: i64, updated: i64, removed: i64, errors: i64) -> Result<()> {
        let c = self.acquire();
        c.execute(
            "UPDATE scan_runs SET ended_at = ?1, added = ?2, updated = ?3, removed = ?4, errors = ?5 WHERE id = ?6",
            params![now(), added, updated, removed, errors, run],
        )?;
        Ok(())
    }

    pub fn last_scan(&self, library_id: &str) -> Result<Option<LastScan>> {
        let c = self.acquire();
        let row = c
            .query_row(
                "SELECT ended_at, added, updated, removed FROM scan_runs WHERE library_id = ?1 ORDER BY id DESC LIMIT 1",
                params![library_id],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .optional()?;
        Ok(row)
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

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_db(tag: &str) -> (Db, std::path::PathBuf) {
        let p = std::env::temp_dir().join(format!("shortstube-test-{tag}-{}.db", std::process::id()));
        let db = Db::open(&p).unwrap();
        (db, p)
    }

    fn cleanup(p: &std::path::Path) {
        let _ = std::fs::remove_file(p);
        let _ = std::fs::remove_file(format!("{}-wal", p.display()));
        let _ = std::fs::remove_file(format!("{}-shm", p.display()));
    }

    fn seed_media(db: &Db, lib: &str, n: i64) {
        for i in 0..n {
            let folder = if i % 3 == 0 { "" } else if i % 3 == 1 { "a" } else { "a/b" };
            let name = format!("v{i}.mp4");
            let rel = if folder.is_empty() { name.clone() } else { format!("{folder}/{name}") };
            let id = db.upsert_media(lib, &rel, folder, &name, 100 + i, 1000 + i, 0, false, "").unwrap();
            // Test fixtures bypass the pipeline: pretend probe + cover finished and publish them.
            db.set_probe(id, "h264", "aac", 720, 1280).unwrap();
            db.mark_published(id).unwrap();
        }
    }

    /// Hidden fixture: entries inserted by the scanner but not yet published.
    fn seed_hidden(db: &Db, lib: &str, n: i64) {
        for i in 0..n {
            let name = format!("h{i}.mp4");
            db.upsert_media(lib, &name, "", &name, 100 + i, 1000 + i, 0, false, "").unwrap();
        }
    }

    #[test]
    fn new_entries_stay_hidden_until_published() {
        let (db, p) = temp_db("publish");
        seed_hidden(&db, "lib1", 3);
        // Newly indexed entries are pending (hidden from the catalogue).
        assert_eq!(db.media_count("lib1").unwrap(), 0);
        assert_eq!(db.pending_pipeline_count().unwrap(), 3);

        // Publish after the pipeline: probe and cover must be present.
        let id = db.media_index("lib1").unwrap()[0].0;
        db.set_probe(id, "h264", "aac", 720, 1280).unwrap();
        db.mark_published(id).unwrap();
        assert_eq!(db.media_count("lib1").unwrap(), 1);
        assert_eq!(db.pending_pipeline_count().unwrap(), 2);
        // Cover candidates only include entries whose probe finished.
        assert!(db.cover_candidates().unwrap().is_empty());
        let second = db.media_index("lib1").unwrap()[1].0;
        db.set_probe(second, "hevc", "aac", 720, 1280).unwrap();
        let cands = db.cover_candidates().unwrap();
        assert_eq!(cands.len(), 1);
        assert_eq!(cands[0].id, second);

        cleanup(&p);
    }

    #[test]
    fn rank_is_deterministic_without_collisions() {
        assert_eq!(media_rank(7, 42), media_rank(7, 42));
        assert_ne!(media_rank(7, 42), media_rank(8, 42));
        let mut v: Vec<i64> = (0..500).map(|i| media_rank(7, i)).collect();
        v.sort();
        v.dedup();
        assert_eq!(v.len(), 500);
    }

    #[test]
    fn feed_cursor_matches_offset_and_never_repeats() {
        let (db, p) = temp_db("feed");
        seed_media(&db, "lib1", 60);
        let libs = vec!["lib1".to_string()];
        let seed = 12345u32;

        let mut by_offset = Vec::new();
        for page in 0..3 {
            let rows = db.feed_page(&libs, None, seed, 24, page * 24).unwrap();
            by_offset.extend(rows.iter().map(|r| r.id));
        }
        assert_eq!(by_offset.len(), 60);

        let mut cursor_seen = Vec::new();
        let mut after: Option<(i64, i64)> = None;
        loop {
            let rows = match after {
                None => db.feed_page(&libs, None, seed, 24, 0).unwrap(),
                Some(a) => db.feed_page_after(&libs, None, seed, 24, a).unwrap(),
            };
            if rows.is_empty() {
                break;
            }
            cursor_seen.extend(rows.iter().map(|r| r.id));
            let last = rows.last().unwrap();
            after = Some((media_rank(seed, last.id), last.id));
            if rows.len() < 24 {
                break;
            }
        }
        assert_eq!(cursor_seen, by_offset);
        let mut uniq = cursor_seen.clone();
        uniq.sort();
        uniq.dedup();
        assert_eq!(uniq.len(), 60);

        // Folder filter: "a" includes a/b; "a/b" includes only its own subtree.
        assert_eq!(db.feed_page(&libs, Some("a"), seed, 100, 0).unwrap().len(), 40);
        assert_eq!(db.feed_page(&libs, Some("a/b"), seed, 100, 0).unwrap().len(), 20);
        assert_eq!(db.feed_page(&libs, Some(""), seed, 100, 0).unwrap().len(), 20);

        // Different seeds produce different orders.
        let other: Vec<i64> = db.feed_page(&libs, None, seed + 1, 24, 0).unwrap().iter().map(|r| r.id).collect();
        assert_ne!(other, by_offset[..24].to_vec());
        cleanup(&p);
    }

    #[test]
    fn progress_set_delete_roundtrip() {
        let (db, p) = temp_db("progress");
        seed_media(&db, "lib1", 2);
        let uid = db.create_user("tester", "hash", "user").unwrap();
        let ids: Vec<i64> = db
            .feed_page(&["lib1".to_string()], None, 1, 10, 0)
            .unwrap()
            .iter()
            .map(|r| r.id)
            .collect();
        db.set_progress(uid, ids[0], 30.0, 120.0).unwrap();
        db.set_progress(uid, ids[1], 5.0, 120.0).unwrap();
        let m = db.progress_map(uid, &ids).unwrap();
        assert_eq!(m.get(&ids[0]), Some(&(30.0, 120.0)));
        assert_eq!(m.len(), 2);
        db.delete_progress(uid, ids[0]).unwrap();
        let m = db.progress_map(uid, &ids).unwrap();
        assert_eq!(m.len(), 1);
        assert!(!m.contains_key(&ids[0]));
        cleanup(&p);
    }

    #[test]
    fn probe_failures_leave_the_queue_and_can_be_reset() {
        let (db, p) = temp_db("probefail");
        let id = db.upsert_media("lib", "a.mp4", "", "a.mp4", 10, 100, 0, false, "").unwrap();
        assert_eq!(db.pending_probes("lib").unwrap().len(), 1);
        db.set_probe_failed(id, true).unwrap();
        assert!(db.pending_probes("lib").unwrap().is_empty(), "failed probe must not be retried");
        let (probe, transcode, missing, pending) = db.problem_counts().unwrap();
        assert_eq!((probe, transcode, missing, pending), (1, 0, 0, 1));
        assert_eq!(db.problem_rows("probe", 10, 0).unwrap().len(), 1);
        assert_eq!(db.reset_probe_failures().unwrap(), 1);
        assert_eq!(db.pending_probes("lib").unwrap().len(), 1);
        assert_eq!(db.problem_counts().unwrap().0, 0);
        cleanup(&p);
    }

    #[test]
    fn retired_rows_are_not_resurrected_by_a_later_change() {
        let (db, p) = temp_db("retired");
        let id = db.upsert_media("lib", "a.mkv", "", "a.mkv", 10, 100, 0, false, "").unwrap();
        db.set_probe(id, "hevc", "aac", 1920, 1080).unwrap();
        db.set_status(id, STATUS_RETIRED).unwrap();
        let again = db.upsert_media("lib", "a.mkv", "", "a.mkv", 11, 200, 0, false, "").unwrap();
        assert_eq!(id, again);
        let rows = db.media_index("lib").unwrap();
        let row = rows.iter().find(|r| r.0 == id).unwrap();
        assert_eq!(row.7, STATUS_RETIRED, "retired entries stay hidden even when the original changes");
        assert_eq!(row.4, 0, "the row is still present, not missing");
        cleanup(&p);
    }

}
