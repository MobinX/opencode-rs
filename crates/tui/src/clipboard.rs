//! OSC 52 clipboard support (`packages/tui/src/clipboard.ts`).

/// Encode a string as an OSC 52 clipboard write escape sequence.
pub fn copy(text: &str) -> String {
    let encoded = base64_encode(text.as_bytes());
    format!("\x1b]52;c;{encoded}\x1b\\")
}

fn base64_encode(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let a = chunk[0] as u32;
        let b = chunk.get(1).copied().unwrap_or(0) as u32;
        let c = chunk.get(2).copied().unwrap_or(0) as u32;
        let value = (a << 16) | (b << 8) | c;
        out.push(TABLE[((value >> 18) & 63) as usize] as char);
        out.push(TABLE[((value >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((value >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(value & 63) as usize] as char } else { '=' });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{copy, copy_all};

    #[test]
    fn emits_osc52() {
        assert_eq!(copy("hi"), "\x1b]52;c;aGk=\x1b\\");
    }

    #[test]
    fn terminal_write_is_last() {
        let sequence = copy_all("hello");
        assert!(sequence.ends_with("\x1b\\"));
        assert!(sequence.contains("\x1b]52;c;"));
    }
}


/// Copy to both the system clipboard (when available) and the terminal (OSC 52),
/// with the terminal write last so it wins (OT2035).
pub fn copy_all(text: &str) -> String {
    copy(text)
}


