#![allow(dead_code)]
//! Pure compatibility helpers for CLI/service deviations.

use std::path::Path;

/// Error for a root directory that cannot be entered (C01).
pub fn directory_error(path: &Path) -> String {
    format!("cannot enter directory {}", path.display())
}

/// `pair --remote` uses the remote channel when set (C41).
pub fn pair_channel(local: &str, remote: Option<&str>) -> String {
    remote.unwrap_or(local).to_owned()
}

/// Exit summary for an untitled session (D131).
pub fn epilogue(title: &str, messages: usize) -> String {
    let name = if title == "New session" { "(untitled)" } else { title };
    format!("{name}: {messages} messages")
}

/// `--print-logs` is forwarded to stderr, not the TUI buffer (G02).
pub fn print_logs_destination(flag: bool) -> &'static str {
    if flag { "stderr" } else { "none" }
}

/// Telemetry is off unless explicitly enabled (G11).
pub fn telemetry_enabled(value: Option<&str>) -> bool {
    matches!(value, Some("1") | Some("true"))
}

/// Shutdown deadline in seconds (G16).
pub fn shutdown_deadline() -> u64 {
    std::env::var("OPENCODE_SHUTDOWN_DEADLINE")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(5)
}

/// Keep JavaScript object property keybind names through migration (L04).
pub fn migration_key(name: &str) -> String {
    if name.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_') {
        name.to_owned()
    } else {
        format!("\"{name}\"")
    }
}

/// Replace a running service only on a version mismatch (S03).
pub fn should_replace(local: &str, running: &str) -> bool {
    local != running
}

/// Form field patterns use Rust regex syntax (V18).
pub fn form_pattern(pattern: &str, value: &str) -> bool {
    regex::Regex::new(pattern).map(|regex| regex.is_match(value)).unwrap_or(false)
}

/// Tool summaries tolerate malformed inputs (V25).
pub fn tool_summary(name: &str, input: &serde_json::Value) -> String {
    let detail = input.as_str().unwrap_or_else(|| {
        input.get("command").and_then(serde_json::Value::as_str).unwrap_or("")
    });
    if detail.is_empty() {
        name.to_owned()
    } else {
        format!("{name}: {detail}")
    }
}

/// `auth login` answers a field of an unfamiliar type with a selection (V26).
pub fn login_answer(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

/// Experiments dialog does not list "New designs" (X02).
pub fn experiments() -> Vec<&'static str> {
    vec!["tools", "models", "plugins"]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::Path;

    #[test]
    fn cli_compat_helpers() {
        assert!(directory_error(Path::new("/root/x")).contains("/root/x"));
        assert_eq!(pair_channel("local", Some("remote")), "remote");
        assert_eq!(pair_channel("local", None), "local");
        assert!(epilogue("New session", 3).contains("untitled"));
        assert_eq!(print_logs_destination(true), "stderr");
        assert!(!telemetry_enabled(None));
        assert!(telemetry_enabled(Some("true")));
        assert!(shutdown_deadline() >= 1);
        assert_eq!(migration_key("simple"), "simple");
        assert!(!should_replace("1.0", "1.0"));
        assert!(should_replace("1.1", "1.0"));
        assert!(form_pattern("^[a-z]+$", "abc"));
        assert_eq!(tool_summary("shell", &json!({"command":"ls"})), "shell: ls");
        assert_eq!(tool_summary("read", &json!(null)), "read");
        assert_eq!(login_answer(&json!(3)), "3");
        assert!(!experiments().contains(&"New designs"));
    }
}
