//! Users, sessions and database maintenance.

use super::*;
use rusqlite::{params, OptionalExtension};

impl Db {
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
}

impl User {
}
