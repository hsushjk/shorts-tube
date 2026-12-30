//! Online presence: tracks signed-in users and anonymous visitors so the idle auto-scan only runs
//! when nobody is using the service.
//!
//! Keying follows Kokona-Radio: a browser gets a random `sid` (stored in localStorage) and sends
//! it with its heartbeat; the server also accepts the real client IP as a fallback. An entry is
//! online while it sent a heartbeat within `TTL_SECS`.

use crate::state::AppState;
use serde::Deserialize;
use std::collections::HashMap;

/// An entry counts as online while its last heartbeat is younger than this (seconds).
pub const TTL_SECS: i64 = 25;
/// Presence entries older than this are pruned from memory.
const PRUNE_SECS: i64 = 300;
const MAX_ENTRIES: usize = 8192;

#[derive(Deserialize)]
pub struct PresenceReq {
    /// Stable anonymous visitor identifier generated in the browser (8-64 URL-safe chars).
    #[serde(default)]
    pub sid: Option<String>,
}

/// Builds the presence key: `sid:<sid>` for a valid browser session id, otherwise `ip:<address>`.
pub fn presence_key(sid: Option<&str>, ip: &str) -> String {
    if let Some(sid) = sid {
        let s = sid.trim();
        if (8..=64).contains(&s.len())
            && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
        {
            return format!("sid:{s}");
        }
    }
    format!("ip:{ip}")
}

/// Records a heartbeat for the current visitor and returns the current online count.
///
/// O(1) in the common case: insert/overwrite under a single lock and count in the same pass.
/// Expired-entry pruning is a separate periodic task (`prune`), so heartbeats no longer scan the
/// whole map on every request.
pub fn touch(st: &AppState, sid: Option<&str>, ip: &str) -> usize {
    let now = chrono::Utc::now().timestamp();
    if let Ok(mut map) = st.presence.lock() {
        let key = presence_key(sid, ip);
        map.insert(key, now);
        if map.len() > MAX_ENTRIES {
            // Hard ceiling: drop the oldest entries so a burst of distinct IPs cannot grow the
            // map without bound between prune ticks.
            let mut times: Vec<i64> = map.values().copied().collect();
            times.sort_unstable();
            let cutoff = times[times.len() - MAX_ENTRIES];
            map.retain(|_, t| *t > cutoff);
        }
        return map.values().filter(|t| now - **t <= TTL_SECS).count();
    }
    0
}

/// Drops entries that stopped heart-beating long ago. Called periodically, not per request.
pub fn prune(st: &AppState) {
    let now = chrono::Utc::now().timestamp();
    if let Ok(mut map) = st.presence.lock() {
        map.retain(|_, t| now - *t <= PRUNE_SECS);
    }
}

/// Number of online visitors (signed-in users and anonymous visitors).
pub fn online_count(st: &AppState) -> usize {
    let now = chrono::Utc::now().timestamp();
    st.presence
        .lock()
        .map(|m: std::sync::MutexGuard<HashMap<String, i64>>| {
            m.values().filter(|t| now - **t <= TTL_SECS).count()
        })
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presence_key_prefers_valid_sid_and_falls_back_to_ip() {
        assert_eq!(presence_key(Some("abcdefgh"), "1.2.3.4"), "sid:abcdefgh");
        assert_eq!(presence_key(Some("a-b_c12345"), "1.2.3.4"), "sid:a-b_c12345");
        assert_eq!(presence_key(Some("short"), "1.2.3.4"), "ip:1.2.3.4");
        assert_eq!(presence_key(Some("bad space!!"), "1.2.3.4"), "ip:1.2.3.4");
        assert_eq!(presence_key(Some("x".repeat(65).as_str()), "1.2.3.4"), "ip:1.2.3.4");
        assert_eq!(presence_key(None, "::1"), "ip:::1");
    }
}
