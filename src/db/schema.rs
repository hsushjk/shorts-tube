//! Schema creation and versioned migrations.

use super::*;

impl Db {
    pub(super) fn migrate(&self) -> Result<()> {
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
        // Trigram FTS index for substring search on file_name/folder. Kept in sync by triggers so
        // every write path (scan, transcode rename, delete) stays consistent. FTS5 is compiled
        // into the bundled SQLite; if a platform build lacks it we fall back to LIKE at query time.
        let fts_available = tx
            .execute_batch(
                r#"
                CREATE VIRTUAL TABLE IF NOT EXISTS media_fts USING fts5(
                    file_name, folder, tokenize='trigram'
                );
                CREATE TRIGGER IF NOT EXISTS media_fts_ai AFTER INSERT ON media BEGIN
                    INSERT INTO media_fts(rowid, file_name, folder) VALUES (new.id, new.file_name, new.folder);
                END;
                CREATE TRIGGER IF NOT EXISTS media_fts_ad AFTER DELETE ON media BEGIN
                    DELETE FROM media_fts WHERE rowid = old.id;
                END;
                CREATE TRIGGER IF NOT EXISTS media_fts_au AFTER UPDATE OF file_name, folder ON media BEGIN
                    DELETE FROM media_fts WHERE rowid = old.id;
                    INSERT INTO media_fts(rowid, file_name, folder) VALUES (new.id, new.file_name, new.folder);
                END;
                "#,
            )
            .is_ok();
        if fts_available {
            // Backfill once (empty index while the media table already has rows).
            let indexed: i64 = tx.query_row("SELECT COUNT(*) FROM media_fts", [], |r| r.get(0)).unwrap_or(0);
            let rows: i64 = tx.query_row("SELECT COUNT(*) FROM media", [], |r| r.get(0)).unwrap_or(0);
            if indexed == 0 && rows > 0 {
                let _ = tx.execute("INSERT INTO media_fts(rowid, file_name, folder) SELECT id, file_name, folder FROM media", []);
            }
        }
        // Schema version: bump whenever the statements above gain a new step. A database written
        // by a newer build is rejected instead of being silently half-understood.
        const SCHEMA_VERSION: i64 = 3;
        let ver: i64 = tx.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if ver > SCHEMA_VERSION {
            anyhow::bail!("数据库由更新版本的程序创建（schema {ver} > {SCHEMA_VERSION}），请升级程序");
        }
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        tx.commit()?;
        self.set_fts_available(fts_available);
        Ok(())
    }
}
