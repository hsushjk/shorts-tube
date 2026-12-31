//! Media index, feed/search queries and folder aggregation.

use super::*;
use anyhow::Result;
use rusqlite::{params, params_from_iter, types::Value, OptionalExtension};

impl Db {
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
    ///
    /// Uses the trigram FTS5 index when available (substring matches of >= 3 characters, or short
    /// queries that can be turned into a `LIKE` against the tiny FTS table). Falls back to the
    /// original LIKE scan when the index is unavailable.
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
        let c = self.acquire();
        if self.fts_available() {
            return search_page_fts(&c, library_ids, name_hit_libs, needle, limit, offset);
        }
        search_page_like(&c, library_ids, name_hit_libs, needle, limit, offset)
    }

    /// Cursor variant of search (ordered by mtime DESC, id DESC) used for stable deep paging.
    pub fn search_page_after(
        &self,
        library_ids: &[String],
        name_hit_libs: &[String],
        needle: &str,
        limit: usize,
        after: (i64, i64),
    ) -> Result<(Vec<VideoRow>, i64)> {
        if library_ids.is_empty() {
            return Ok((vec![], 0));
        }
        let c = self.acquire();
        let rows = search_rows_with_cursor(
            &c,
            self.fts_available(),
            library_ids,
            name_hit_libs,
            needle,
            limit,
            after,
        )?;
        let total = search_total(&c, self.fts_available(), library_ids, name_hit_libs, needle)?;
        Ok((rows, total))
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
}

fn search_match_cond(use_fts: bool, library_ids: &[String], name_hit_libs: &[String], needle: &str) -> (String, Vec<Value>) {
    let lib_ph = placeholders(library_ids.len());
    let mut cond = if use_fts {
        format!("missing = 0 AND status = 0 AND library_id IN ({lib_ph}) AND id IN (SELECT rowid FROM media_fts WHERE media_fts MATCH ?)")
    } else {
        format!("missing = 0 AND status = 0 AND library_id IN ({lib_ph}) AND (file_name LIKE ? ESCAPE '\\' OR folder LIKE ? ESCAPE '\\'")
    };
    let mut vals: Vec<Value> = library_ids.iter().cloned().map(Value::from).collect();
    if use_fts {
        vals.push(Value::from(fts_query(needle)));
    } else {
        let pat = format!("%{}%", escape_like(needle));
        vals.push(pat.clone().into());
        vals.push(pat.into());
    }
    let hit_libs: Vec<&String> = name_hit_libs.iter().filter(|id| library_ids.contains(id)).collect();
    if !hit_libs.is_empty() {
        if use_fts {
            let hit_ph = placeholders(hit_libs.len());
            cond.push_str(&format!(" OR (missing = 0 AND status = 0 AND library_id IN ({hit_ph}))"));
        } else {
            cond.push_str(&format!(" OR library_id IN ({})", placeholders(hit_libs.len())));
        }
        for id in &hit_libs {
            vals.push((*id).clone().into());
        }
    }
    if !use_fts {
        cond.push(')');
    }
    (cond, vals)
}

/// Build a trigram FTS5 MATCH query. Quotes make punctuation literal; for < 3 chars trigram cannot
/// match, so callers with short needles fall back to LIKE on the FTS table.
fn fts_query(needle: &str) -> String {
    format!("\"{}\"", needle.replace('"', "\"\""))
}

fn search_total(c: &rusqlite::Connection, use_fts: bool, library_ids: &[String], name_hit_libs: &[String], needle: &str) -> Result<i64> {
    // Short queries (< 3 chars) cannot be answered by a trigram index; count with LIKE directly.
    if use_fts && needle.chars().count() < 3 {
        return search_page_like_count(c, library_ids, name_hit_libs, needle);
    }
    let (cond, vals) = search_match_cond(use_fts, library_ids, name_hit_libs, needle);
    let sql = format!("SELECT COUNT(*) FROM media WHERE {cond}");
    Ok(c.query_row(&sql, params_from_iter(vals.iter()), |r| r.get(0))?)
}

fn search_page_like_count(c: &rusqlite::Connection, library_ids: &[String], name_hit_libs: &[String], needle: &str) -> Result<i64> {
    let (cond, vals) = search_match_cond(false, library_ids, name_hit_libs, needle);
    let sql = format!("SELECT COUNT(*) FROM media WHERE {cond}");
    Ok(c.query_row(&sql, params_from_iter(vals.iter()), |r| r.get(0))?)
}

fn search_rows_with_cursor(
    c: &rusqlite::Connection,
    use_fts: bool,
    library_ids: &[String],
    name_hit_libs: &[String],
    needle: &str,
    limit: usize,
    after: (i64, i64),
) -> Result<Vec<VideoRow>> {
    let use_fts = use_fts && needle.chars().count() >= 3;
    let (cond, mut vals) = search_match_cond(use_fts, library_ids, name_hit_libs, needle);
    let sql = format!(
        "SELECT id, library_id, rel_path, folder, file_name, size, mtime, has_ass, thumb_ready,
                subs, vcodec, acodec, width, height, status
         FROM media WHERE ({cond}) AND (mtime < ? OR (mtime = ? AND id < ?))
         ORDER BY mtime DESC, id DESC LIMIT ?"
    );
    vals.push(after.0.into());
    vals.push(after.0.into());
    vals.push(after.1.into());
    vals.push((limit as i64).into());
    let mut st = c.prepare(&sql)?;
    let rows = st.query_map(params_from_iter(vals.iter()), map_video)?.collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(rows)
}

fn search_page_fts(
    c: &rusqlite::Connection,
    library_ids: &[String],
    name_hit_libs: &[String],
    needle: &str,
    limit: usize,
    offset: usize,
) -> Result<(Vec<VideoRow>, i64)> {
    // Trigram tokenizer needs at least 3 characters; short needles use LIKE (bounded by the tiny
    // FTS index only when we can, otherwise the media table).
    if needle.chars().count() < 3 {
        return search_page_like(c, library_ids, name_hit_libs, needle, limit, offset);
    }
    let (cond, mut vals) = search_match_cond(true, library_ids, name_hit_libs, needle);
    let sql = format!(
        "SELECT id, library_id, rel_path, folder, file_name, size, mtime, has_ass, thumb_ready,
                subs, vcodec, acodec, width, height, status, COUNT(*) OVER() AS total
         FROM media WHERE {cond} ORDER BY mtime DESC, id DESC LIMIT ? OFFSET ?"
    );
    vals.push((limit as i64).into());
    vals.push((offset as i64).into());
    let mut st = c.prepare(&sql)?;
    let mut rows: Vec<(VideoRow, i64)> = Vec::new();
    let mut qr = st.query(params_from_iter(vals.iter()))?;
    while let Some(row) = qr.next()? {
        rows.push((map_video(row)?, row.get::<_, i64>(15)?));
    }
    let total = match rows.first() {
        Some((_, n)) => *n,
        None if offset > 0 => search_total(c, true, library_ids, name_hit_libs, needle)?,
        None => 0,
    };
    Ok((rows.into_iter().map(|(v, _)| v).collect(), total))
}

fn search_page_like(
    c: &rusqlite::Connection,
    library_ids: &[String],
    name_hit_libs: &[String],
    needle: &str,
    limit: usize,
    offset: usize,
) -> Result<(Vec<VideoRow>, i64)> {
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
        None if offset > 0 => c.query_row(
            &format!("SELECT COUNT(*) FROM media WHERE {cond}"),
            params_from_iter(vals.iter()),
            |r| r.get(0),
        )?,
        None => 0,
    };
    Ok((rows.into_iter().map(|(v, _)| v).collect(), total))
}
