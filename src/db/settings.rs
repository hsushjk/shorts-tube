//! Settings, user preferences and scan records.

use super::*;
use rusqlite::{params, OptionalExtension};

impl Db {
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
