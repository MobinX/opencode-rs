//! Port of `packages/schema/src/identifier.ts`.
//!
//! Ids are `12 hex chars + 14 base62 chars`. The hex prefix encodes
//! `(timestamp_ms * 0x1000 + counter)` in 6 bytes, optionally bitwise-complemented
//! for descending order (sessions sort newest-first). The counter resets whenever
//! the millisecond ticks, mirroring the TS module state.
//!
//! The backend at opencode.ai validates that a session id's embedded timestamp is
//! fresh on first contact, so ids must be minted at creation time, never invented.

use std::sync::Mutex;
use std::sync::OnceLock;

const LENGTH: usize = 26;
const CHARS: &[u8; 62] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";

struct State {
    last_timestamp: i64,
    counter: u64,
}

static STATE: OnceLock<Mutex<State>> = OnceLock::new();

/// Fallback entropy when `/dev/urandom` is unavailable: splitmix64 over the
/// nanosecond clock XORed with a stack address.
fn fallback_bytes(out: &mut [u8]) {
    let mut seed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9E3779B97F4A7C15)
        ^ (&out as *const _ as u64);
    for slot in out.iter_mut() {
        seed = seed.wrapping_add(0x9E3779B97F4A7C15);
        let mut z = seed;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58476D1CE4E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D049BB133111EB);
        *slot = (z ^ (z >> 31)) as u8;
    }
}

fn random_bytes(out: &mut [u8]) {
    use std::io::Read;
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        if f.read_exact(out).is_ok() {
            return;
        }
    }
    fallback_bytes(out);
}

fn state() -> &'static Mutex<State> {
    STATE.get_or_init(|| Mutex::new(State { last_timestamp: 0, counter: 0 }))
}

/// `Identifier.create(descending, timestamp = Date.now())`.
pub fn create(descending: bool, timestamp: i64) -> String {
    let (counter, _) = {
        let mut st = state().lock().unwrap_or_else(|e| e.into_inner());
        if timestamp != st.last_timestamp {
            st.last_timestamp = timestamp;
            st.counter = 0;
        }
        st.counter += 1;
        (st.counter, ())
    };
    let current = (timestamp as u64).wrapping_mul(0x1000).wrapping_add(counter);
    let value: u64 = if descending { !current } else { current };

    let mut time = String::with_capacity(12);
    for index in 0..6 {
        time.push_str(&format!("{:02x}", (value >> (40 - 8 * index)) & 0xff));
    }

    let mut bytes = [0u8; LENGTH - 12];
    random_bytes(&mut bytes);
    let mut id = time;
    id.extend(bytes.iter().map(|b| CHARS[(*b % 62) as usize] as char));
    id
}

/// `Identifier.ascending()` — messages, parts, and other ordered records.
pub fn ascending() -> String {
    create(false, crate::now_ms())
}

/// `Identifier.descending()` — sessions sort newest-first by id.
pub fn descending() -> String {
    create(true, crate::now_ms())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Serializes tests that depend on the global counter: any interleaved
    /// mint with a different timestamp resets it.
    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn matches_ts_parity_fixture_f3() {
        // Oracle: packages/cli-rs/parity/oracle/F.3-identifier.ts minting into a fresh
        // module state; fixtures: packages/cli-rs/parity/fixtures/F.3/identifier.json.
        // The counter persists across same-ms calls and resets on any timestamp change.
        let seq: &[(bool, i64, usize, &str)] = &[
            (false, 1_717_171_717_000, 1, "fcf690388001"),
            (false, 1_717_171_717_000, 1, "fcf690388002"),
            (true, 1_717_171_717_000, 1, "03096fc77ffc"),
            (true, 1_717_171_717_001, 1, "03096fc76ffe"),
            (false, 1_717_171_717_000, 1, "fcf690388001"),
            (false, 0, 1, "000000000001"),
            (true, 0, 1, "fffffffffffd"),
            (false, 1_800_000_000_123, 4_096, "3185c507c000"),
            (false, 1_800_000_000_123, 1, "3185c507c001"),
            (true, 1_800_000_000_123, 3, "ce7a3af83ffb"),
            (false, 68_719_476_735, 1, "fffffffff001"),
        ];
        let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        for (descending, timestamp, repeat, prefix) in seq {
            let mut last = String::new();
            for _ in 0..*repeat {
                last = create(*descending, *timestamp);
            }
            assert_eq!(&last[..12], *prefix, "descending={descending} ts={timestamp}");
        }
    }

    #[test]
    fn shape() {
        let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let id = create(true, 1_000);
        assert_eq!(id.len(), 26);
        assert!(id[..12].chars().all(|c| c.is_ascii_hexdigit()));
        assert!(id[12..].chars().all(|c| c.is_ascii_alphanumeric()));
        let asc = create(false, 2_000);
        assert_eq!(asc.len(), 26);
    }

    /// All state-dependent checks in one test: parallel tests share the global
    /// counter and would interleave mints into the sequence.
    #[test]
    fn state_sequence() {
        let _g = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        // Descending: low 12 bits are the complement of the counter.
        let ts = 1_717_171_717_123;
        let v = u64::from_str_radix(&create(true, ts)[..12], 16).unwrap();
        assert_eq!(v & 0xfff, 0xffe); // ~counter1 — matches observed TS ids ending "ffe"

        // Counter advances within the same ms.
        let a = u64::from_str_radix(&create(false, ts)[..12], 16).unwrap();
        let b = u64::from_str_radix(&create(false, ts)[..12], 16).unwrap();
        assert_eq!(b, a + 1);
    }
}
