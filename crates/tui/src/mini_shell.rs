//! Scrollback mini shell and view semantics (M01/M05/M07, O89, O92, OT2042).

use crate::mini::Mini;
use std::collections::VecDeque;

/// `!` shell turns are shown even when tools are hidden (M07).
pub fn show_shell_turn(line: &str, tools: &str) -> Option<String> {
    if tools == "hide" && !line.starts_with('!') {
        return None;
    }
    Some(line.to_owned())
}

/// Footer views for the mini prompt (M05).
pub fn footer_view(view: &str) -> String {
    match view {
        "sessions" => "sessions".to_owned(),
        "models" => "models".to_owned(),
        "tools" => "tools".to_owned(),
        _ => "prompt".to_owned(),
    }
}

/// Reasoning visibility follows `/settings` (O89 mini subagent thinking).
pub fn reasoning_visible(settings: &str) -> bool {
    settings.contains("reasoning") && !settings.contains("reasoning=hide")
}

/// Shell list keeps shells created and exited during its read (O92).
#[derive(Clone, Debug)]
pub struct ShellList {
    pub shells: VecDeque<String>,
    pub limit: usize,
}

impl ShellList {
    pub fn new(limit: usize) -> Self {
        Self {
            shells: VecDeque::new(),
            limit: limit.max(1),
        }
    }

    pub fn created(&mut self, id: &str) {
        if self.shells.len() >= self.limit {
            self.shells.pop_front();
        }
        self.shells.push_back(id.to_owned());
    }

    pub fn exited(&mut self, id: &str) {
        if let Some(shell) = self.shells.iter_mut().find(|shell| *shell == id) {
            *shell = format!("{id} (exited)");
        }
    }
}

/// Footer growth keeps transcript rows in split terminals (OT2042).
pub fn footer_growth(lines: usize, footer_rows: usize) -> usize {
    lines.saturating_sub(footer_rows)
}

/// Interpret a mini shell command line (M01/M03/M11/M15).
pub fn mini_command(line: &str) -> Option<&'static str> {
    match line.trim() {
        "/exit" => Some("exit"),
        "/help" => Some("help"),
        "/clear" => Some("clear"),
        _ if line.starts_with('!') => Some("shell"),
        _ => None,
    }
}

/// Feed a shell turn into the mini scrollback.
pub fn push_turn(mini: &mut Mini, line: &str, tools: &str) {
    if let Some(text) = show_shell_turn(line, tools) {
        mini.push(&text);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mini_behaviors() {
        assert!(show_shell_turn("! ls", "hide").is_some());
        assert!(show_shell_turn("hello", "hide").is_none());
        assert_eq!(footer_view("models"), "models");
        assert!(reasoning_visible("reasoning=show"));
        assert!(!reasoning_visible("reasoning=hide"));
        let mut shells = ShellList::new(2);
        shells.created("a");
        shells.created("b");
        shells.created("c");
        shells.exited("b");
        assert_eq!(shells.shells.len(), 2);
        assert!(shells.shells.iter().any(|shell| shell.contains("exited")));
        assert_eq!(footer_growth(10, 2), 8);
        assert_eq!(mini_command("/exit"), Some("exit"));
        assert_eq!(mini_command("! pwd"), Some("shell"));
        let mut mini = Mini::new(Vec::new());
        push_turn(&mut mini, "! ls", "hide");
        assert_eq!(mini.lines, vec!["! ls"]);
    }
}
