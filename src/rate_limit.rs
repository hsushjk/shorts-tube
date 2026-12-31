//! In-memory per-key sliding-window rate limiter.
//!
//! Each key remembers the window it was created with, so lazy cleanup never evicts or expires
//! entries belonging to a different (longer) window. Sharing one map between the global API
//! limiter (60 s) and login/registration limits (60 s / 300 s) used to let the shorter window
//! purge the longer one.

use std::collections::HashMap;
use std::sync::Mutex;

const MAX_KEYS: usize = 2048;

#[derive(Default)]
struct Entry {
    window_secs: i64,
    hits: Vec<i64>,
}

#[derive(Default)]
pub struct RateLimiter {
    map: Mutex<HashMap<String, Entry>>,
}

impl RateLimiter {
    /// Allows one attempt for `key` if fewer than `max` attempts happened within `window_secs`.
    pub fn allow(&self, key: &str, max: usize, window_secs: i64, now: i64) -> bool {
        let mut map = self.map.lock().unwrap_or_else(|e| e.into_inner());
        // Drop only entries that are themselves expired under their OWN window.
        if map.len() > MAX_KEYS {
            map.retain(|_, e| e.hits.iter().any(|t| now - *t < e.window_secs));
            // Still too many live keys: evict the least recently active ones other than `key`.
            while map.len() > MAX_KEYS && !map.contains_key(key) {
                let oldest = map
                    .iter()
                    .filter(|(k, _)| k.as_str() != key)
                    .min_by_key(|(_, e)| e.hits.iter().copied().max().unwrap_or(0).saturating_add(e.window_secs))
                    .map(|(k, _)| k.clone());
                match oldest {
                    Some(k) => {
                        map.remove(&k);
                    }
                    None => break,
                }
            }
        }
        let entry = map.entry(key.to_string()).or_default();
        // A key is always called with one window; if a longer window is requested, keep the longer.
        if window_secs > entry.window_secs {
            entry.window_secs = window_secs;
        }
        let win = if entry.window_secs > 0 { entry.window_secs } else { window_secs };
        entry.hits.retain(|t| now - *t < win);
        if entry.hits.len() >= max {
            return false;
        }
        entry.hits.push(now);
        true
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.map.lock().unwrap_or_else(|e| e.into_inner()).len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_are_isolated() {
        let rl = RateLimiter::default();
        // 300s window key registered once.
        assert!(rl.allow("register:1.2.3.4", 5, 300, 1000));
        // Fill the map past MAX_KEYS with 60s global keys from a later time, so the retention
        // pass runs while the registration entry is still live but older than 60s.
        for i in 0..(MAX_KEYS + 10) {
            assert!(rl.allow(&format!("g:10.0.0.{i}"), 600, 60, 1061));
        }
        // The registration entry (own window 300s) must survive the 60s-window cleanup.
        assert!(rl.allow("register:1.2.3.4", 5, 300, 1061));
        for _ in 0..3 {
            assert!(rl.allow("register:1.2.3.4", 5, 300, 1062));
        }
        assert!(!rl.allow("register:1.2.3.4", 5, 300, 1063), "5th attempt in 300s window must be limited");
        // After the 300s window expires it is allowed again.
        assert!(rl.allow("register:1.2.3.4", 5, 300, 1400));
    }

    #[test]
    fn global_cleanup_does_not_reset_other_windows() {
        let rl = RateLimiter::default();
        // Two hits on a 300s-window key at t=0/1 (limit 2).
        assert!(rl.allow("login:x", 2, 300, 0));
        assert!(rl.allow("login:x", 2, 300, 1));
        // 2049 one-minute-window keys at t=0 put the map over the cap; they are expired at t=62.
        for i in 0..(MAX_KEYS + 1) {
            assert!(rl.allow(&format!("g:y{i}"), 600, 60, 0));
        }
        // Next global call at t=62 triggers lazy cleanup. A cleanup using the caller's 60s window
        // for every entry would drop the login hits (62 > 60), letting this one through.
        assert!(rl.allow("g:new", 600, 60, 62));
        assert!(!rl.allow("login:x", 2, 300, 63));
        assert!(rl.len() <= MAX_KEYS + 1);
    }

    #[test]
    fn limits_within_window() {
        let rl = RateLimiter::default();
        assert!(rl.allow("k", 3, 60, 100));
        assert!(rl.allow("k", 3, 60, 110));
        assert!(rl.allow("k", 3, 60, 120));
        assert!(!rl.allow("k", 3, 60, 130));
        // Sliding: first hit (100) expires at 160.
        assert!(rl.allow("k", 3, 60, 160));
    }
}
