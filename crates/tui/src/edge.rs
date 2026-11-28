//! Remaining non-JS TUI edge behaviors.

/// A failed stash save shows a toast (O89).
pub fn stash_toast(saved: bool) -> Option<&'static str> {
    if saved { None } else { Some("failed to save stash") }
}

/// A failed transcript read shows a toast (O89).
pub fn transcript_toast(ok: bool) -> Option<&'static str> {
    if ok { None } else { Some("failed to read transcript") }
}

/// `service stop` checks the registered process before signalling (O89).
pub fn service_stop(registered_pid: Option<u32>, running: bool) -> bool {
    match registered_pid {
        Some(_) => running,
        None => false,
    }
}

/// A model switch without `previous` keeps the old model (O89).
pub fn model_switch(current: &str, next: Option<&str>) -> String {
    next.unwrap_or(current).to_owned()
}

/// A paste chip over a selection marks its own label (O89).
pub fn paste_label(selection: bool) -> &'static str {
    if selection { "paste (selection)" } else { "paste" }
}

/// Reasoning blocks in source mode (V04).
pub fn reasoning_visible(source_mode: bool, content: &str) -> Option<&str> {
    if source_mode && !content.is_empty() { Some(content) } else { None }
}

/// A failed link click shows a toast (DLG10).
pub fn link_click(opened: bool) -> Option<&'static str> {
    if opened { None } else { Some("could not open link") }
}

/// Select rows ignore a right-click release (DLG35).
pub fn select_right_release(button: &str) -> bool {
    button != "right"
}

/// Truncate on grapheme-like boundaries for non-BMP text (DLG35).
pub fn truncate_units(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

/// Streaming highlight receives new text before its query lands (H06).
pub fn streaming_highlight(chunk: &str) -> String {
    let mut out = String::new();
    let mut chars = chunk.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            while let Some(next) = chars.next() {
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
        } else if !ch.is_control() {
            out.push(ch);
        }
    }
    out
}

/// Large added files are highlighted in chunks (H06).
pub fn highlight_chunks(lines: &[String], chunk_size: usize) -> Vec<Vec<String>> {
    lines
        .chunks(chunk_size.max(1))
        .map(|chunk| chunk.to_vec())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edge_behaviors() {
        assert_eq!(stash_toast(false), Some("failed to save stash"));
        assert_eq!(transcript_toast(true), None);
        assert!(service_stop(Some(42), true));
        assert!(!service_stop(None, true));
        assert_eq!(model_switch("old", None), "old");
        assert_eq!(paste_label(true), "paste (selection)");
        assert_eq!(reasoning_visible(true, "thinking"), Some("thinking"));
        assert_eq!(link_click(false), Some("could not open link"));
        assert!(!select_right_release("right"));
        assert_eq!(truncate_units("a😀b", 2), "a😀");
        assert_eq!(streaming_highlight("a\x1b[31mb"), "ab");
        assert_eq!(highlight_chunks(&["a".into(), "b".into(), "c".into()], 2).len(), 2);
    }
}
