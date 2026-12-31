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

    #[test]
    fn fts_search_matches_like_including_punctuation_and_unicode() {
        let (db, p) = temp_db("fts");
        seed_media(&db, "lib1", 5);
        // Rename one to contain punctuation and CJK characters.
        let id = db.media_index("lib1").unwrap()[0].0;
        db.finish_transcode(id, "中文 测试(1).mp4", "a", "中文 测试(1).mp4", 10, 100, 720, 1280).unwrap();
        db.mark_published(id).unwrap();
        let libs = vec!["lib1".to_string()];
        assert!(db.fts_available());
        let (indexed, media) = db.fts_counts();
        assert_eq!(indexed, media, "every media row must be indexed in media_fts");
        // Substring of >= 3 chars via FTS.
        let (rows, total) = db.search_page(&libs, &[], "测试(1", 10, 0).unwrap();
        assert_eq!(total, 1);
        assert_eq!(rows[0].id, id);
        // Short query (< 3 chars) falls back to LIKE.
        let (rows, total) = db.search_page(&libs, &[], "中", 10, 0).unwrap();
        assert_eq!(total, 1);
        assert_eq!(rows[0].id, id);
        // LIKE wildcard characters in the needle must be literal.
        let (_, total) = db.search_page(&libs, &[], "%", 10, 0).unwrap();
        assert_eq!(total, 0);
        // Query with quotes does not error and matches nothing.
        let (_, total) = db.search_page(&libs, &[], "a\"b", 10, 0).unwrap();
        assert_eq!(total, 0);
        // Cursor variant pages through all matches without repeats.
        let mut seen = Vec::new();
        let mut after: Option<(i64, i64)> = None;
        loop {
            let rows = match after {
                None => db.search_page(&libs, &[], "v", 2, 0).unwrap().0,
                Some(a) => db.search_page_after(&libs, &[], "v", 2, a).unwrap().0,
            };
            if rows.is_empty() {
                break;
            }
            for r in &rows {
                seen.push(r.id);
            }
            let last = rows.last().unwrap();
            after = Some((last.mtime, last.id));
            if rows.len() < 2 {
                break;
            }
        }
        let mut uniq = seen.clone();
        uniq.sort();
        uniq.dedup();
        assert_eq!(seen.len(), uniq.len(), "cursor search must not repeat rows");
        // The renamed file no longer contains "v": the other four still match.
        assert_eq!(seen.len(), 4);
        cleanup(&p);
    }
