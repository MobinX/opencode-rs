//! Port of `packages/util/src/**`.
//! File, module, and item names follow the TypeScript source.

pub mod identifier;
pub mod jsonc;
pub mod lock;
pub mod paths;
pub mod watch;

/// Short unique id with the same shape as the branded TS ids.
///
/// Entity ids (sessions, messages, parts, ...) must use this: the opencode.ai
/// backend validates the embedded timestamp of session ids on first use.
pub fn uid(prefix: &str) -> String {
    // Sessions sort newest-first (descending); everything else ascending.
    let descending = prefix == "ses";
    format!("{}_{}", prefix, identifier::create(descending, now_ms()))
}

use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// Milliseconds since the Unix epoch (`Date.now()`).
pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

/// Truncate a string to at most `max` bytes, cutting on a char boundary.
pub fn truncate(s: &str, max: usize) -> String {
    if s.len() <= max {
        return s.to_owned();
    }
    let mut end = max;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...", &s[..end])
}
