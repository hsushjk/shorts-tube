//! Media scanning: incremental index diff and codec probing, driven by the mandatory
//! pre-processing pipeline (see pipeline.rs).
//!
//! Scanning is explicit: the admin page's single "扫描媒体库" button or the idle auto-scan while
//! nobody is online. Nothing rescans on startup. New or changed entries are inserted hidden
//! (pending) and are only published by the pipeline after probe, transcode (if needed), and cover.

use crate::config::{Config, Library};
use crate::pipeline::PipelineState;
use crate::state::AppState;
use crate::subs;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Upper bound for one ffprobe run; a stuck probe must not keep the pipeline "running" forever.
const PROBE_TIMEOUT_SECS: u64 = 60;

/// Scans every configured library and probes new/changed files.
pub fn scan_all(st: &Arc<AppState>, ps: &Arc<PipelineState>) {
    let cfg = st.config();
    let total_libs = cfg.libraries.len();
    ps.set_phase_k("scan", "phase.scan.all", vec![total_libs.to_string()], format!("扫描媒体库（共 {total_libs} 个）"));
    for lib in cfg.libraries.iter() {
        if ps.cancelled() {
            return;
        }
        let run_id = match st.db.start_scan(&lib.id) {
            Ok(id) => Some(id),
            Err(e) => {
                tracing::error!("开始扫描记录失败 {}: {e}", lib.id);
                ps.update(|p| p.errors += 1);
                None
            }
        };
        ps.set_phase_k("scan", "phase.scan.lib", vec![lib.name.clone()], format!("扫描媒体库：{}", lib.name));
        st.logs.info_k("log.scan.start", vec![lib.name.clone(), lib.path.clone()], format!("扫描媒体库「{}」：{}", lib.name, lib.path));
        let (added, updated, removed, errors) =
            scan_library(st, &cfg, lib, ps);
        ps.update(|p| {
            p.added += added;
            p.updated += updated;
            p.removed += removed;
            p.errors += errors;
        });
        st.logs.info_k(
            "log.scan.done",
            vec![lib.name.clone(), added.to_string(), updated.to_string(), removed.to_string(), errors.to_string()],
            format!("扫描完成「{}」：新增 {} · 更新 {} · 移除 {} · 错误 {}", lib.name, added, updated, removed, errors),
        );
        if !ps.cancelled() {
            ps.set_phase_k("probe", "phase.probe.lib", vec![lib.name.clone()], format!("检测编码：{}", lib.name));
            let probe_errors = probe_library(st, lib, ps);
            ps.update(|p| p.errors += probe_errors);
        }
        if let Some(run_id) = run_id {
            let _ = st
                .db
                .finish_scan(run_id, added as i64, updated as i64, removed as i64, errors as i64);
        }
    }
    let protected = ps.snapshot().protected;
    for name in protected {
        tracing::warn!(
            "媒体库「{name}」没有扫到任何视频（可能是磁盘未挂载或目录为空），已保留原有索引"
        );
    }
}

/// Returns (added, updated, removed, errors).
fn scan_library(
    st: &Arc<AppState>,
    cfg: &Config,
    lib: &Library,
    ps: &Arc<PipelineState>,
) -> (u64, u64, u64, u64) {
    let db = &st.db;
    let data_dir = &st.data_dir;
    let root = PathBuf::from(&lib.path);
    if !root.is_dir() {
        tracing::warn!("媒体库 {} 路径不存在或不是目录: {}", lib.id, lib.path);
        ps.update(|p| p.protected.push(lib.name.clone()));
        return (0, 0, 0, 0);
    }

    // (id, size, mtime, missing, has_ass, subs, status)
    /// (id, size, mtime, mtime_ms, missing, has_ass, subs, status)
    type Known = (i64, i64, i64, i64, i64, bool, String, i64);
    let known: HashMap<String, Known> = match db.media_index(&lib.id) {
        Ok(rows) => rows
            .into_iter()
            .map(|(id, rel, size, mtime, missing, has_ass, subs, status, mtime_ms)| {
                (rel, (id, size, mtime, mtime_ms, missing, has_ass, subs, status))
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
    // Directories/files we could not read. A partial view of the library must never be treated as
    // "everything else was deleted".
    let mut unreadable = 0u64;
    let mut seen: HashSet<String> = HashSet::new();

    let mut stack = vec![root.clone()];
    while let Some(dir) = stack.pop() {
        if ps.cancelled() {
            break;
        }
        let rd = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(e) => {
                tracing::warn!("读取目录失败 {}: {e}", dir.display());
                errors += 1;
                unreadable += 1;
                continue;
            }
        };
        let mut entries: Vec<(PathBuf, std::fs::Metadata)> = Vec::new();
        for entry in rd.flatten() {
            let path = entry.path();
            let Ok(meta_fs) = entry.metadata() else {
                unreadable += 1;
                continue;
            };
            entries.push((path, meta_fs));
        }
        let dir_video_count = entries
            .iter()
            .filter(|(p, m)| m.is_file() && p.extension().and_then(|e| e.to_str()).map(|e| cfg.accepted_ext(e)).unwrap_or(false))
            .count() as u64;
        ps.update(|p| p.scan_total += dir_video_count);
        let mut sidecars: Vec<(String, u64)> = Vec::new();
        for (path, meta_fs) in entries.iter() {
            if meta_fs.is_file() {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    if !name.starts_with('.') && subs::is_sidecar_file_name(name) {
                        sidecars.push((name.to_string(), meta_fs.len()));
                    }
                }
            }
        }
        sidecars.sort();
        sidecars.dedup();
        let sidecar_index = subs::SidecarIndex::build(&sidecars);

        for (path, meta_fs) in entries.iter() {
            if ps.cancelled() {
                break;
            }
            if meta_fs.is_dir() {
                if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
                    if name.starts_with('.') {
                        continue;
                    }
                }
                stack.push(path.clone());
                continue;
            }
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
            ps.update(|p| {
                p.scan_done += 1;
                if p.scan_done % 200 == 0 || p.scan_total <= 20 {
                    p.message = format!("扫描 {}/{}", p.scan_done, p.scan_total.max(p.scan_done));
                    p.message_key = "phase.scan.progress".to_string();
                    p.message_args = vec![p.scan_done.to_string(), p.scan_total.max(p.scan_done).to_string()];
                }
            });

            let size = meta_fs.len() as i64;
            let mtime = meta_fs
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs() as i64)
                .unwrap_or(0);
            // Sub-second precision: rewrites inside the same second would otherwise look unchanged
            // and keep a stale probe result / poster.
            let mtime_ms = meta_fs
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);

            let folder = rel.parent().map(|p| p.to_string_lossy().replace('\\', "/")).unwrap_or_default();
            let tracks = subs::collect_subs(&file_name, &sidecar_index);
            let has_ass = tracks.iter().any(|t| t.kind == "ass");
            let subs_json = serde_json::to_string(&tracks).unwrap_or_else(|_| "[]".into());

            match known.get(&rel_s) {
                Some((id, old_size, old_mtime, old_mtime_ms, missing, old_has_ass, old_subs, _status)) => {
                    let same_meta = *old_size == size
                        && *old_mtime == mtime
                        && (*old_mtime_ms == mtime_ms || *old_mtime_ms == 0);
                    let subs_changed = *old_has_ass != has_ass || *old_subs != subs_json;
                    if same_meta && !subs_changed {
                        if *missing != 0 {
                            if let Err(e) = db.unmark_missing(*id) {
                                tracing::warn!("恢复 missing 失败 {rel_s}: {e}");
                                errors += 1;
                            } else {
                                updated += 1;
                            }
                        }
                    } else if same_meta && subs_changed {
                        // Upserting refreshes missing = 0, so a file that came back with new
                        // sidecar tracks is no longer marked as gone.
                        if let Err(e) = db.upsert_media(
                            &lib.id, &rel_s, &folder, &file_name, size, mtime, mtime_ms, has_ass,
                            &subs_json,
                        ) {
                            tracing::warn!("更新字幕索引失败 {rel_s}: {e}");
                            errors += 1;
                        } else {
                            updated += 1;
                        }
                    } else {
                        let id = *id;
                        if let Err(e) = db.upsert_media(
                            &lib.id, &rel_s, &folder, &file_name, size, mtime, mtime_ms, has_ass,
                            &subs_json,
                        ) {
                            tracing::warn!("更新索引失败 {rel_s}: {e}");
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
                        &lib.id, &rel_s, &folder, &file_name, size, mtime, mtime_ms, has_ass,
                        &subs_json,
                    ) {
                        tracing::warn!("写入索引失败 {rel_s}: {e}");
                        errors += 1;
                    } else {
                        added += 1;
                    }
                }
            }
        }
    }

    let mut removed = 0u64;
    if !ps.cancelled() && unreadable == 0 {
        if seen.is_empty() && !known.is_empty() {
            tracing::warn!(
                "媒体库 {} 扫到 0 个视频（索引有 {} 条），跳过缺失标记",
                lib.id,
                known.len()
            );
            ps.update(|p| {
                if !p.protected.contains(&lib.name) {
                    p.protected.push(lib.name.clone());
                }
            });
        } else {
            let gone: Vec<i64> = known
                .iter()
                .filter(|(rel, (_, _, _, _, missing, _, _, _))| *missing == 0 && !seen.contains(*rel))
                .map(|(_, (id, _, _, _, _, _, _, _))| *id)
                .collect();
            if !gone.is_empty() {
                match db.mark_missing(&gone) {
                    Ok(n) => {
                        removed = n as u64;
                        // Only drop cached covers once the index change is committed.
                        for id in &gone {
                            remove_media_cache(data_dir, *id);
                        }
                    }
                    Err(e) => {
                        tracing::warn!("标记缺失失败 {}: {e}", lib.id);
                        errors += 1;
                    }
                }
            }
        }
    } else if unreadable > 0 {
        tracing::warn!(
            "媒体库 {} 有 {unreadable} 个目录/条目读取失败，跳过缺失标记",
            lib.id
        );
        ps.update(|p| {
            if !p.protected.contains(&lib.name) {
                p.protected.push(lib.name.clone());
            }
        });
    }
    (added, updated, removed, errors)
}

/// Probes files that still need a codec probe; returns the number of failed probes.
fn probe_library(st: &Arc<AppState>, lib: &Library, ps: &Arc<PipelineState>) -> u64 {
    let pending = match st.db.pending_probes(&lib.id) {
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
    let root = PathBuf::from(&lib.path);
    let queue = Arc::new(Mutex::new(VecDeque::from(pending)));
    let failures = Arc::new(Mutex::new(0u64));
    let done = Arc::new(Mutex::new(0u64));
    let base_probed = ps.snapshot().probed;
    ps.update(|p| {
        p.probe_total += total;
        p.probe_done = base_probed;
    });
    st.logs.info_k("log.probe.need", vec![lib.name.clone(), total.to_string()], format!("媒体库「{}」需要检测编码 {} 个文件", lib.name, total));
    let workers = 2;
    let mut handles = Vec::new();
    for _ in 0..workers {
        let queue = Arc::clone(&queue);
        let failures = Arc::clone(&failures);
        let done = Arc::clone(&done);
        let db = st.db.clone();
        let root = root.clone();
        let ps = Arc::clone(ps);
        let logs = Arc::clone(&st.logs);
        handles.push(std::thread::spawn(move || loop {
            if ps.cancelled() {
                return;
            }
            let next = { queue.lock().unwrap().pop_front() };
            let Some((id, rel)) = next else { return };
            let path = root.join(&rel);
            let probed = probe_file(&path);
            let ok = match &probed {
                Some((vcodec, acodec, width, height)) => {
                    if let Err(e) = db.set_probe(id, vcodec, acodec, *width, *height) {
                        tracing::warn!("写入编码信息失败 {rel}: {e}");
                        false
                    } else {
                        true
                    }
                }
                None => false,
            };
            if !ok {
                // Record the failure permanently (value = 1) so the row leaves the probe queue;
                // otherwise every scan would retry the same broken file forever.
                let _ = db.set_probe_failed(id, true);
                *failures.lock().unwrap() += 1;
                logs.warn_k("log.probe.fail", vec![path.display().to_string()], format!("无法探测编码：{}", path.display()));
                tracing::warn!("无法探测编码: {}", path.display());
            }
            let n = {
                let mut d = done.lock().unwrap();
                *d += 1;
                *d
            };
            let (probe_done, probe_total) = {
                let mut p = ps.progress_lock();
                p.probed = base_probed + n;
                p.probe_done = base_probed + n;
                let line = format!("检测编码 {}/{}", n, total);
                p.message = line;
                p.message_key = "phase.probe.progress".to_string();
                p.message_args = vec![n.to_string(), total.to_string()];
                (p.probe_done, p.probe_total.max(p.probe_done))
            };
            if probe_done % 200 == 0 {
                logs.info_k("log.probe.progress", vec![probe_done.to_string(), probe_total.to_string()], format!("正在检测编码 {probe_done}/{probe_total}"));
            }
        }));
    }
    for h in handles {
        let _ = h.join();
    }
    let f = *failures.lock().unwrap();
    f
}

/// Runs ffprobe and returns (video codec, audio codec, width, height).
pub fn probe_file(path: &Path) -> Option<(String, String, i64, i64)> {
    let mut cmd = std::process::Command::new("ffprobe");
    cmd.arg("-v")
        .arg("error")
        .arg("-print_format")
        .arg("json")
        .arg("-show_entries")
        .arg("stream=codec_type,codec_name,width,height")
        .arg(path);
    let out = run_capture(cmd, Duration::from_secs(PROBE_TIMEOUT_SECS))?;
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

/// Runs a command with a hard timeout and captures stdout. stderr is discarded so a flooded error
/// pipe can never block the child.
fn run_capture(mut cmd: std::process::Command, timeout: Duration) -> Option<std::process::Output> {
    let mut child = cmd
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let mut stdout = Vec::new();
                if let Some(mut s) = child.stdout.take() {
                    use std::io::Read;
                    let _ = s.read_to_end(&mut stdout);
                }
                return Some(std::process::Output {
                    status,
                    stdout,
                    stderr: Vec::new(),
                });
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// Removes derived caches under the data directory (cover, failure marker, transcode cache);
/// source files are untouched.
pub fn remove_media_cache(data_dir: &Path, id: i64) {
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
