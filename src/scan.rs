//! Media scanning follows the index-and-manual-scan model of traditional media servers.
//!
//! Behavior:
//! - No scan on startup; the previous index is reused (fast startup).
//! - A manual scan diffs against the index: additions, mtime/size changes, subtitle changes, and files
//!   that disappeared from disk (marked missing; records are retained).
//! - Scanning runs on a background thread; the frontend polls progress.

use crate::config::{Config, Library};
use crate::db::{Db, STATUS_PENDING, STATUS_READY, STATUS_RETIRED};
use crate::subs;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

#[derive(Debug, Default, Clone, Serialize)]
pub struct ScanProgress {
    pub library_id: String,
    pub running: bool,
    pub scanned: u64,
    pub added: u64,
    pub updated: u64,
    pub removed: u64,
    pub errors: u64,
    /// Files whose container/codec probe finished in this run.
    pub probed: u64,
    /// Files that needed a probe when this run started.
    pub probe_total: u64,
    pub phase: String,
    /// Libraries skipped by the empty-mount guard (the frontend prompts the administrator).
    pub protected: Vec<String>,
}

#[derive(Default)]
pub struct ScanState {
    pub progress: Arc<Mutex<ScanProgress>>,
    pub running: AtomicBool,
    pub cancel: Arc<AtomicBool>,
    /// Force scan: mark entries missing even when no files were found (suspected unmounted disk).
    pub force: AtomicBool,
}

impl ScanState {
    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }

    pub fn snapshot(&self) -> ScanProgress {
        self.progress.lock().unwrap().clone()
    }

    /// Starts a scan; returns false if one is already running.
    /// When `force` is true, finding zero files marks all entries missing.
    pub fn spawn_scan(self: &Arc<Self>, cfg: Arc<Config>, db: Db, data_dir: PathBuf, force: bool) -> bool {
        if self.running.swap(true, Ordering::SeqCst) {
            return false;
        }
        self.cancel.store(false, Ordering::SeqCst);
        self.force.store(force, Ordering::SeqCst);
        let this = Arc::clone(self);
        std::thread::spawn(move || {
            this.run(cfg, db, data_dir);
            this.running.store(false, Ordering::SeqCst);
            let mut p = this.progress.lock().unwrap();
            p.running = false;
            if p.phase != "cancelled" {
                p.phase = "done".into();
            }
        });
        true
    }

    fn run(&self, cfg: Arc<Config>, db: Db, data_dir: PathBuf) {
        let total = ScanProgress {
            running: true,
            phase: "indexing".into(),
            ..Default::default()
        };
        {
            let mut p = self.progress.lock().unwrap();
            *p = total.clone();
        }

        // Progress counters accumulate across libraries.
        let mut acc: (u64, u64, u64, u64) = (0, 0, 0, 0);
        for lib in cfg.libraries.iter() {
            if self.cancel.load(Ordering::Relaxed) {
                let mut p = self.progress.lock().unwrap();
                p.phase = "cancelled".into();
                return;
            }
            let run_id = match db.start_scan(&lib.id) {
                Ok(id) => id,
                Err(e) => {
                    tracing::error!("开始扫描记录失败 {}: {e}", lib.id);
                    continue;
                }
            };
            let stats = self.scan_library(&cfg, &db, lib, acc, &data_dir);
            acc.0 += stats.0;
            acc.1 += stats.1;
            acc.2 += stats.2;
            acc.3 += stats.3;
            if !self.cancel.load(Ordering::Relaxed) {
                let probe_errors = self.probe_library(&db, lib);
                acc.3 += probe_errors;
                // Route probed files into the playable index or the waiting queue.
                self.route_library(&cfg, &db, lib);
            }
            let _ = db.finish_scan(
                run_id,
                stats.0 as i64,
                stats.1 as i64,
                stats.2 as i64,
                stats.3 as i64,
            );
        }

        let mut p = self.progress.lock().unwrap();
        p.added = acc.0;
        p.updated = acc.1;
        p.removed = acc.2;
        p.errors = acc.3;
        p.phase = "done".into();
        p.running = false;
    }

    /// Returns (added, updated, removed, errors).
    fn scan_library(
        &self,
        cfg: &Config,
        db: &Db,
        lib: &Library,
        base: (u64, u64, u64, u64),
        data_dir: &Path,
    ) -> (u64, u64, u64, u64) {
        let root = PathBuf::from(&lib.path);
        if !root.is_dir() {
            tracing::warn!("媒体库 {} 路径不存在或不是目录: {}", lib.id, lib.path);
            if self.force.load(Ordering::Relaxed) {
                // Administrator confirmed a force scan: mark the whole library missing while keeping records and likes.
                let ids: Vec<i64> = db
                    .media_index(&lib.id)
                    .map(|rows| rows.into_iter().filter(|r| r.4 == 0).map(|r| r.0).collect())
                    .unwrap_or_default();
                if !ids.is_empty() {
                    let removed = db.mark_missing(&ids).unwrap_or(0) as u64;
                    for id in &ids {
                        remove_media_cache(data_dir, *id);
                    }
                    return (0, 0, removed, 0);
                }
                return (0, 0, 0, 0);
            }
            self.progress.lock().unwrap().protected.push(lib.name.clone());
            return (0, 0, 0, 0);
        }

        // (id, size, mtime, missing, has_ass, subs, status)
        type Known = (i64, i64, i64, i64, bool, String, i64);
        let known: HashMap<String, Known> = match db.media_index(&lib.id) {
            Ok(rows) => rows
                .into_iter()
                .map(|(id, rel, size, mtime, missing, has_ass, subs, status)| {
                    (rel, (id, size, mtime, missing, has_ass, subs, status))
                })
                .collect(),
            Err(e) => {
                tracing::error!("读取索引失败 {}: {e}", lib.id);
                return (0, 0, 0, 1);
            }
        };

        let mut added = 0u64;
        let mut updated = 0u64;
        let mut errors = 0u64;
        let mut seen: HashSet<String> = HashSet::new();

        let mut stack = vec![root.clone()];
        while let Some(dir) = stack.pop() {
            if self.cancel.load(Ordering::Relaxed) {
                break;
            }
            let rd = match std::fs::read_dir(&dir) {
                Ok(e) => e,
                Err(e) => {
                    tracing::warn!("读取目录失败 {}: {e}", dir.display());
                    errors += 1;
                    continue;
                }
            };
            // Read directory entries once: videos, subdirectories, and sidecar subtitles.
            let mut entries: Vec<(PathBuf, std::fs::Metadata)> = Vec::new();
            for entry in rd.flatten() {
                let path = entry.path();
                let Ok(meta_fs) = entry.metadata() else { continue };
                entries.push((path, meta_fs));
            }
            let mut sidecars: Vec<String> = Vec::new();
            for (path, meta_fs) in entries.iter() {
                if meta_fs.is_file() {
                    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                        if !name.starts_with('.') && subs::is_sidecar_file_name(name) {
                            sidecars.push(name.to_string());
                        }
                    }
                }
            }
            sidecars.sort();
            sidecars.dedup();

            for (path, meta_fs) in entries.iter() {
                if self.cancel.load(Ordering::Relaxed) {
                    break;
                }
                if meta_fs.is_dir() {
                    // Skip hidden directories (.thumbnails, .git, ...).
                    if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                        if name.starts_with('.') {
                            continue;
                        }
                    }
                    stack.push(path.clone());
                    continue;
                }
                // Skip hidden files (.DS_Store, macOS ._ resource forks, ...).
                let file_name = path.file_name().and_then(|n| n.to_str()).unwrap_or("").to_string();
                if file_name.is_empty() || file_name.starts_with('.') {
                    continue;
                }
                let Some(ext) = path.extension().and_then(|e| e.to_str()) else { continue };
                if !cfg.accepted_ext(ext) {
                    continue;
                }
                let Ok(rel) = path.strip_prefix(&root) else { continue };
                let rel_s = rel.to_string_lossy().replace('\\', "/");
                seen.insert(rel_s.clone());

                let size = meta_fs.len() as i64;
                let mtime = meta_fs
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_secs() as i64)
                    .unwrap_or(0);

                let folder = rel.parent().map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default();
                let tracks = subs::collect_subs(&file_name, &sidecars, cfg.media.ass_enabled);
                let has_ass = tracks.iter().any(|t| t.kind == "ass");
                let subs_json = serde_json::to_string(&tracks).unwrap_or_else(|_| "[]".into());

                match known.get(&rel_s) {
                    Some((id, old_size, old_mtime, missing, old_has_ass, old_subs, _status)) => {
                        let same_meta = *old_size == size && *old_mtime == mtime;
                        let subs_changed = *old_has_ass != has_ass || *old_subs != subs_json;
                        if same_meta && !subs_changed {
                            // Metadata unchanged. If the entry was previously marked missing (for example,
                            // scanned while the disk was not mounted), it must be restored; otherwise the
                            // index would hide it permanently.
                            if *missing != 0 {
                                if let Err(e) = db.unmark_missing(*id) {
                                    tracing::error!("恢复 missing 失败 {rel_s}: {e}");
                                    errors += 1;
                                } else {
                                    updated += 1;
                                }
                            }
                        } else if same_meta && subs_changed {
                            // Video unchanged; only subtitle/danmaku sidecars changed, so update subs.
                            if let Err(e) = db.upsert_media(
                                &lib.id, &rel_s, &folder, &file_name, size, mtime, has_ass, &subs_json,
                            ) {
                                tracing::error!("更新字幕索引失败 {rel_s}: {e}");
                                errors += 1;
                            } else {
                                updated += 1;
                            }
                        } else {
                            // Content or timestamp changed: old cover, failure marker, and transcode
                            // cache are invalidated.
                            let id = *id;
                            if let Err(e) = db.upsert_media(
                                &lib.id, &rel_s, &folder, &file_name, size, mtime, has_ass, &subs_json,
                            ) {
                                tracing::error!("更新索引失败 {rel_s}: {e}");
                                errors += 1;
                            } else {
                                let _ = db.unmark_missing(id);
                                let _ = db.reset_thumb(id);
                                remove_media_cache(data_dir, id);
                                updated += 1;
                            }
                        }
                    }
                    None => {
                        if let Err(e) = db.upsert_media(
                            &lib.id, &rel_s, &folder, &file_name, size, mtime, has_ass, &subs_json,
                        ) {
                            tracing::error!("写入索引失败 {rel_s}: {e}");
                            errors += 1;
                        } else {
                            added += 1;
                        }
                    }
                }

                {
                    let mut p = self.progress.lock().unwrap();
                    p.scanned += 1;
                    p.added = base.0 + added;
                    p.updated = base.1 + updated;
                    p.removed = base.2;
                    p.errors = base.3 + errors;
                }
            }
        }

        // Removals: entries present in the index but absent from disk are marked missing (likes are retained).
        let mut removed = 0u64;
        if !self.cancel.load(Ordering::Relaxed) {
            if seen.is_empty() && !known.is_empty() && !self.force.load(Ordering::Relaxed) {
                // Empty-mount guard: finding zero files while an index exists almost always means
                // the disk is not mounted or the directory was emptied accidentally. Refuse to mark
                // entries missing and let the UI prompt the administrator.
                tracing::warn!(
                    "媒体库 {} 扫到 0 个视频（索引有 {} 条），跳过缺失标记",
                    lib.id,
                    known.len()
                );
                self.progress.lock().unwrap().protected.push(lib.name.clone());
            } else {
                let gone: Vec<i64> = known
                    .iter()
                    .filter(|(rel, _)| !seen.contains(*rel))
                    .map(|(_, (id, _, _, _, _, _, _))| *id)
                    .collect();
                if !gone.is_empty() {
                    removed = db.mark_missing(&gone).unwrap_or(0) as u64;
                    // Remove orphaned covers, failure markers, and transcode caches for these entries.
                    for id in &gone {
                        remove_media_cache(data_dir, *id);
                    }
                }
            }
        }

        {
            let mut p = self.progress.lock().unwrap();
            p.added = base.0 + added;
            p.updated = base.1 + updated;
            p.removed = base.2 + removed;
            p.errors = base.3 + errors;
        }
        (added, updated, removed, errors)
    }
}

impl ScanState {
    /// Marks every probed entry as playable, waiting for conversion, or a retained original whose
    /// converted copy already exists. Runs after each probe pass, so newly added or changed files
    /// reach the right part of the index without any manual step.
    fn route_library(&self, cfg: &Config, db: &Db, lib: &Library) -> u64 {
        let rows = match db.media_for_routing(&lib.id) {
            Ok(rows) => rows,
            Err(e) => {
                tracing::error!("读取编码索引失败 {}: {e}", lib.id);
                return 0;
            }
        };
        let root = PathBuf::from(&lib.path);
        let mut changed = 0u64;
        for (id, rel, vcodec, acodec, status) in rows {
            let needs = crate::transcode::needs_transcode(cfg, &rel, &vcodec, &acodec);
            let want = if !needs {
                STATUS_READY
            } else if !cfg.media.transcode_overwrite
                && crate::transcode::transcoded_sibling(&root.join(&rel)).exists()
            {
                // The original is kept on disk but replaced by a converted copy in the catalogue.
                STATUS_RETIRED
            } else {
                STATUS_PENDING
            };
            if want != status {
                if let Err(e) = db.set_status(id, want) {
                    tracing::error!("更新索引状态失败 {rel}: {e}");
                } else {
                    changed += 1;
                }
            }
        }
        changed
    }

    /// Probes container and codecs for indexed files that are new or changed since the last run.
    /// Returns the number of files that could not be probed.
    fn probe_library(&self, db: &Db, lib: &Library) -> u64 {
        let pending = match db.pending_probes(&lib.id) {
            Ok(rows) => rows,
            Err(e) => {
                tracing::error!("读取待探测列表失败 {}: {e}", lib.id);
                return 1;
            }
        };
        if pending.is_empty() {
            return 0;
        }
        let total = pending.len() as u64;
        {
            let mut p = self.progress.lock().unwrap();
            p.phase = "probing".into();
            p.probe_total += total;
        }
        let root = PathBuf::from(&lib.path);
        let queue = Arc::new(Mutex::new(VecDeque::from(pending)));
        let failures = Arc::new(Mutex::new(0u64));
        // Two workers keep the external ffprobe processes bounded on small hosts.
        let workers = 2;
        let mut handles = Vec::new();
        for _ in 0..workers {
            let queue = Arc::clone(&queue);
            let failures = Arc::clone(&failures);
            let cancel = Arc::clone(&self.cancel);
            let progress = Arc::clone(&self.progress);
            let db = db.clone();
            let root = root.clone();
            handles.push(std::thread::spawn(move || loop {
                if cancel.load(Ordering::Relaxed) {
                    return;
                }
                let next = queue.lock().unwrap().pop_front();
                let Some((id, rel)) = next else { return };
                let path = root.join(&rel);
                let probed = probe_file(&path);
                let ok = match &probed {
                    Some((vcodec, acodec, width, height)) => {
                        if let Err(e) = db.set_probe(id, vcodec, acodec, *width, *height) {
                            tracing::error!("写入编码信息失败 {rel}: {e}");
                            false
                        } else {
                            true
                        }
                    }
                    None => false,
                };
                if !ok {
                    // Mark as probed so a broken file does not block every future scan; forcing a
                    // scan (probe=1) retries it.
                    let _ = db.set_probe(id, "", "", 0, 0);
                    *failures.lock().unwrap() += 1;
                    tracing::warn!("无法探测编码: {}", path.display());
                }
                let mut p = progress.lock().unwrap();
                p.probed += 1;
            }));
        }
        for h in handles {
            let _ = h.join();
        }
        let f = *failures.lock().unwrap();
        let mut p = self.progress.lock().unwrap();
        p.phase = "indexing".into();
        f
    }
}

/// Runs ffprobe and returns (video codec, audio codec, width, height).
/// The first video and first audio stream are used; missing values are empty or zero.
fn probe_file(path: &Path) -> Option<(String, String, i64, i64)> {
    let out = std::process::Command::new("ffprobe")
        .arg("-v")
        .arg("error")
        .arg("-print_format")
        .arg("json")
        .arg("-show_entries")
        .arg("stream=codec_type,codec_name,width,height")
        .arg(path)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).ok()?;
    let streams = v.get("streams")?.as_array()?;
    let mut vcodec = String::new();
    let mut acodec = String::new();
    let mut width = 0i64;
    let mut height = 0i64;
    for st in streams {
        match st.get("codec_type").and_then(|x| x.as_str()) {
            Some("video") if vcodec.is_empty() => {
                vcodec = st.get("codec_name").and_then(|x| x.as_str()).unwrap_or("").to_string();
                width = st.get("width").and_then(|x| x.as_i64()).unwrap_or(0);
                height = st.get("height").and_then(|x| x.as_i64()).unwrap_or(0);
            }
            Some("audio") if acodec.is_empty() => {
                acodec = st.get("codec_name").and_then(|x| x.as_str()).unwrap_or("").to_string();
            }
            _ => {}
        }
    }
    if vcodec.is_empty() {
        return None;
    }
    Some((vcodec, acodec, width, height))
}

/// Removes derived caches under the data directory (cover, failure marker, transcode cache);
/// source files are untouched.
fn remove_media_cache(data_dir: &Path, id: i64) {
    let thumb = data_dir.join("thumbs").join(format!("{id}.jpg"));
    let _ = std::fs::remove_file(&thumb);
    let _ = std::fs::remove_file(crate::thumbs::failed_marker(&thumb));
    let tc = data_dir.join("transcode").join(format!("{id}.mp4"));
    let _ = std::fs::remove_file(&tc);
    let _ = std::fs::remove_file(crate::transcode::failed_marker(&tc));
}

/// Same-name .ass / .ASS file in the video's directory (fallback for legacy data).
pub fn ass_for(video: &Path) -> Option<PathBuf> {
    let a = video.with_extension("ass");
    if a.exists() {
        return Some(a);
    }
    let b = video.with_extension("ASS");
    if b.exists() {
        return Some(b);
    }
    None
}
