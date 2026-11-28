//! Terminal escape/key semantics for the native renderer.

/// Legacy Shift+F3 report under the Kitty protocol (OT094).
pub fn legacy_shift_f3(sequence: &str) -> bool {
    sequence.contains("1;3R") || sequence == "\x1b[1;3R"
}

/// `super+backspace` deletes to the start of the line (OT817).
pub fn super_backspace(sequence: &str) -> bool {
    sequence.contains("super+backspace")
}

/// Extmark mouse move over an attachment label (OT2064).
pub fn extmark_mouse(kind: &str, over_label: bool) -> bool {
    over_label && matches!(kind, "down" | "drag")
}

/// Hand pointer over clickable elements (W01).
pub fn hand_pointer(clickable: bool) -> &'static str {
    if clickable { "\x1b[5 q" } else { "\x1b[0 q" }
}

/// Paste chip keeps dark text in dark mode under the system theme (O89).
pub fn paste_chip_fg(dark: bool) -> &'static str {
    if dark { "\x1b[30m" } else { "\x1b[97m" }
}

/// Foreground of a blank row in the compact rail (OT094).
pub fn blank_row_fg() -> &'static str {
    "\x1b[39m"
}

/// A replacing toast does not keep stale fields (T21 handled in sync.rs).
pub fn status_order(status: &str, notification: &str) -> String {
    format!("{status}/{notification}")
}

/// Where attention sounds go outside the terminal TUI (N02).
pub fn sound_output(enabled: bool) -> &'static str {
    if enabled { "bell" } else { "none" }
}

/// DevTools bar follows the runtime channel (T08).
pub fn devtools_channel(channel: &str) -> String {
    format!("devtools:{channel}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_semantics() {
        assert!(legacy_shift_f3("\x1b[1;3R"));
        assert!(super_backspace("super+backspace"));
        assert!(extmark_mouse("drag", true));
        assert!(!extmark_mouse("up", true));
        assert_eq!(hand_pointer(true), "\x1b[5 q");
        assert_eq!(paste_chip_fg(true), "\x1b[30m");
        assert_eq!(blank_row_fg(), "\x1b[39m");
        assert_eq!(status_order("ready", "toast"), "ready/toast");
        assert_eq!(sound_output(false), "none");
        assert_eq!(devtools_channel("dev"), "devtools:dev");
    }
}
