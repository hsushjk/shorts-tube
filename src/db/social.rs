//! Likes, watch history, resume positions and paginated user lists.

use super::*;
use rusqlite::{params, OptionalExtension};

impl Db {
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
}
