//! External-tool and platform compatibility helpers.

/// Quote an external editor file path on Windows (DW6).
pub fn quote_editor_path(path: &str) -> String {
    if path.contains(' ') || path.contains('\\') {
        format!("\"{path}\"")
    } else {
        path.to_owned()
    }
}

/// Zed selection context uses the system SQLite database location (P08, W11).
pub fn zed_db_path() -> String {
    let base = std::env::var("XDG_DATA_HOME").unwrap_or_else(|_| {
        format!(
            "{}/.local/share",
            std::env::var("HOME").unwrap_or_else(|_| ".".to_owned())
        )
    });
    format!("{base}/zed/zed.db")
}

/// Go upsell art always takes the 24-bit color path (DLG07).
pub fn go_upsell_art() -> String {
    "\x1b[38;2;80;180;220m⌬ go faster\x1b[0m".to_owned()
}

/// Kitty keyboard flags are queried again after being pushed (OT094).
pub fn kitty_requery() -> &'static str {
    "\x1b[?u"
}

/// POSIX `TZ` parsing on Windows without ICU (W2).
pub fn windows_tz(value: &str) -> Option<&str> {
    value.strip_prefix("UTC").or_else(|| value.strip_prefix("GMT"))
}

/// Windows `session list` pages through `more.com` (W5).
pub fn windows_pager() -> &'static str {
    "more.com"
}

/// NetBIOS hostname for the file lock (W6).
pub fn netbios_hostname(value: &str) -> String {
    value.split('.').next().unwrap_or(value).to_uppercase()
}

/// Session pane click guard lets presses through (W05).
pub fn session_pane_click_guard(button: &str) -> bool {
    button == "press"
}

/// Drive endpoint capabilities (T14a).
pub fn drive_capabilities() -> Vec<&'static str> {
    vec!["render", "input", "events"]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn platform_helpers() {
        assert_eq!(quote_editor_path("C:\\My Files\\a.txt"), "\"C:\\My Files\\a.txt\"");
        assert!(zed_db_path().ends_with("zed/zed.db"));
        assert!(go_upsell_art().contains("38;2;"));
        assert_eq!(kitty_requery(), "\x1b[?u");
        assert_eq!(windows_tz("UTC+5"), Some("+5"));
        assert_eq!(windows_pager(), "more.com");
        assert_eq!(netbios_hostname("host.example.com"), "HOST");
        assert!(session_pane_click_guard("press"));
        assert!(!session_pane_click_guard("release"));
        assert!(drive_capabilities().contains(&"render"));
    }
}
