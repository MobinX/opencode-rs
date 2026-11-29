//! Port of `packages/tui/src/keymap/**` and `config/keybind.ts`.
//!
//! The default table keeps the native TUI's bindings (so existing scripts keep
//! working) and adds the TypeScript defaults under the `ctrl+x` leader. User
//! overrides are applied by name from `keybinds.<name>` in the config file.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Action {
    Quit,
    Submit,
    Newline,
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    Sessions,
    /// TS binds `ctrl+p` to the command palette.
    Palette,
    Models,
    Help,
    Diff,
    Search,
    Approve,
    Reject,
    Close,
    Tab,
    MouseClick,
    Stash,
    Editor,
    Theme,
    Mini,
    Mcp,
    DeleteToStart,
    ScrollUp,
    ScrollDown,
    /// Clear the input without quitting (TS `prompt.clear`).
    ClearInput,
    /// Interrupt the running turn (TS `session.interrupt`).
    Interrupt,
    NextTab,
    PrevTab,
    CloseTab,
    ReopenTab,
    SessionNew,
    SessionRename,
    SessionDelete,
    SessionExport,
    CycleRecent,
    CycleRecentReverse,
    CycleFavorite,
    ToggleFavorite,
    AgentNext,
    AgentPrev,
    Worktree,
    Subagents,
    Connect,
    Projects,
    AgentsDialog,
    Settings,
    Status,
    Usage,
    WordForward,
    WordBackward,
    DeleteWordForward,
    DeleteWordBackward,
    DeleteToLineEnd,
    Timeline,
    Compact,
    Undo,
    Redo,
    Copy,
    Unknown,
}

/// TS `LeaderDefault`.
pub const LEADER: &str = "ctrl+x";

pub struct Keymap {
    pub bindings: Vec<(String, Action)>,
}

impl Default for Keymap {
    fn default() -> Self {
        Self {
            bindings: vec![
                ("ctrl+c".to_owned(), Action::Quit),
                ("esc".to_owned(), Action::Close),
                ("enter".to_owned(), Action::Submit),
                ("ctrl+j".to_owned(), Action::Newline),
                ("shift+enter".to_owned(), Action::Newline),
                ("alt+enter".to_owned(), Action::Newline),
                ("ctrl+enter".to_owned(), Action::Newline),
                ("backspace".to_owned(), Action::Backspace),
                ("delete".to_owned(), Action::Delete),
                ("left".to_owned(), Action::Left),
                ("right".to_owned(), Action::Right),
                ("up".to_owned(), Action::Up),
                ("down".to_owned(), Action::Down),
                ("home".to_owned(), Action::Home),
                ("end".to_owned(), Action::End),
                ("ctrl+p".to_owned(), Action::Palette),
                ("ctrl+b".to_owned(), Action::Sessions),
                ("ctrl+m".to_owned(), Action::Models),
                ("ctrl+h".to_owned(), Action::Help),
                ("ctrl+d".to_owned(), Action::Diff),
                ("ctrl+f".to_owned(), Action::Search),
                ("tab".to_owned(), Action::Tab),
                ("ctrl+s".to_owned(), Action::Stash),
                ("ctrl+e".to_owned(), Action::Editor),
                ("ctrl+t".to_owned(), Action::Theme),
                ("ctrl+o".to_owned(), Action::Mini),
                ("ctrl+g".to_owned(), Action::Mcp),
                ("super+backspace".to_owned(), Action::DeleteToStart),
                ("mouse".to_owned(), Action::MouseClick),
                ("wheelup".to_owned(), Action::ScrollUp),
                ("wheeldown".to_owned(), Action::ScrollDown),
                // TS defaults via the ctrl+x leader (kept alongside the
                // native bindings so scripts written for either still work).
                ("leader+q".to_owned(), Action::Quit),
                ("leader+l".to_owned(), Action::Sessions),
                ("leader+n".to_owned(), Action::SessionNew),
                ("leader+b".to_owned(), Action::Sessions),
                ("leader+m".to_owned(), Action::Models),
                ("leader+a".to_owned(), Action::AgentsDialog),
                ("leader+w".to_owned(), Action::CloseTab),
                ("leader+g".to_owned(), Action::Timeline),
                ("leader+c".to_owned(), Action::Compact),
                ("leader+u".to_owned(), Action::Undo),
                ("leader+r".to_owned(), Action::Redo),
                ("leader+f".to_owned(), Action::Search),
                ("leader+i".to_owned(), Action::Search),
                ("leader+s".to_owned(), Action::Status),
                ("leader+x".to_owned(), Action::SessionExport),
                ("leader+d".to_owned(), Action::SessionDelete),
                ("leader+e".to_owned(), Action::Editor),
                ("leader+t".to_owned(), Action::Worktree),
                ("leader+y".to_owned(), Action::Copy),
                ("ctrl+tab".to_owned(), Action::NextTab),
                ("alt+down".to_owned(), Action::NextTab),
                ("ctrl+shift+tab".to_owned(), Action::PrevTab),
                ("alt+up".to_owned(), Action::PrevTab),
                ("ctrl+shift+t".to_owned(), Action::ReopenTab),
                ("ctrl+r".to_owned(), Action::SessionRename),
                ("f2".to_owned(), Action::CycleRecent),
                ("shift+f2".to_owned(), Action::CycleRecentReverse),
                ("shift+tab".to_owned(), Action::AgentNext),
                ("ctrl+shift+d".to_owned(), Action::DeleteToLineEnd),
                ("ctrl+k".to_owned(), Action::DeleteToLineEnd),
                ("ctrl+u".to_owned(), Action::DeleteToStart),
                ("alt+f".to_owned(), Action::WordForward),
                ("alt+b".to_owned(), Action::WordBackward),
                ("ctrl+w".to_owned(), Action::DeleteWordBackward),
                ("alt+d".to_owned(), Action::DeleteWordForward),
                ("space".to_owned(), Action::ToggleFavorite),
                ("pagedown".to_owned(), Action::ScrollDown),
                ("pageup".to_owned(), Action::ScrollUp),
            ],
        }
    }
}

impl Keymap {
    pub fn bind(&self, key: &str) -> Action {
        self.bindings
            .iter()
            .find(|(binding, _)| binding == key)
            .map(|(_, action)| *action)
            .unwrap_or(Action::Unknown)
    }

    /// Resolve a second keystroke after the leader to a leader binding.
    pub fn bind_leader(&self, key: &str) -> Action {
        self.bind(&format!("leader+{key}"))
    }

    /// Apply `keybinds.<action> = <key>` style overrides. A `false` / `none`
    /// value removes the binding for that action.
    pub fn apply_overrides(&mut self, overrides: &[(String, String)]) {
        for (name, value) in overrides {
            let Some(action) = action_from_name(name) else { continue };
            self.bindings.retain(|(_, bound)| *bound != action);
            if matches!(value.as_str(), "none" | "false" | "") {
                continue;
            }
            for key in value.split(',') {
                let key = key.trim();
                let key = match key.strip_prefix("<leader>") {
                    Some(rest) => format!("leader+{rest}"),
                    None => key.to_owned(),
                };
                if key.is_empty() || key == "none" {
                    continue;
                }
                self.bindings.push((key, action));
            }
        }
    }
}

/// Map a TS keybind command name to a native action.
pub fn action_from_name(name: &str) -> Option<Action> {
    Some(match name {
        "app.exit" => Action::Quit,
        "command.palette.show" => Action::Palette,
        "help.show" => Action::Help,
        "session.list" => Action::Sessions,
        "session.new" => Action::SessionNew,
        "session.delete" => Action::SessionDelete,
        "session.rename" => Action::SessionRename,
        "session.export" => Action::SessionExport,
        "session.tab.close" => Action::CloseTab,
        "session.tab.next" => Action::NextTab,
        "session.tab.previous" => Action::PrevTab,
        "session.tab.reopen" => Action::ReopenTab,
        "session.interrupt" => Action::Interrupt,
        "session.find" => Action::Search,
        "session.compact" => Action::Compact,
        "session.undo" => Action::Undo,
        "session.redo" => Action::Redo,
        "session.timeline" => Action::Timeline,
        "session.copy" => Action::Copy,
        "model.list" => Action::Models,
        "model.cycle_recent" => Action::CycleRecent,
        "model.cycle_recent_reverse" => Action::CycleRecentReverse,
        "model.dialog.favorite" => Action::ToggleFavorite,
        "mcp.list" => Action::Mcp,
        "agent.list" => Action::AgentsDialog,
        "agent.cycle" => Action::AgentNext,
        "variant.cycle" => Action::Theme,
        "opencode.status" => Action::Status,
        "usage.show" => Action::Usage,
        "open.menu" => Action::Projects,
        "session.move" => Action::Worktree,
        "provider.connect" => Action::Connect,
        "session.child.first" => Action::Subagents,
        "prompt.editor" => Action::Editor,
        "prompt.stash" => Action::Stash,
        "diff.open" => Action::Diff,
        "input.submit" | "prompt.submit" => Action::Submit,
        "input.newline" => Action::Newline,
        "input.backspace" => Action::Backspace,
        "input.delete" => Action::Delete,
        "input.move.left" => Action::Left,
        "input.move.right" => Action::Right,
        "input.line.home" => Action::Home,
        "input.line.end" => Action::End,
        "input.delete.to.line.start" => Action::DeleteToStart,
        "input.delete.to.line.end" => Action::DeleteToLineEnd,
        "input.word.forward" => Action::WordForward,
        "input.word.backward" => Action::WordBackward,
        "input.delete.word.forward" => Action::DeleteWordForward,
        "input.delete.word.backward" => Action::DeleteWordBackward,
        "prompt.history.previous" => Action::Up,
        "prompt.history.next" => Action::Down,
        "session.page.up" => Action::ScrollUp,
        "session.page.down" => Action::ScrollDown,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::{action_from_name, Action, Keymap};

    #[test]
    fn resolves_key_names() {
        let keymap = Keymap::default();
        assert_eq!(keymap.bind("ctrl+c"), Action::Quit);
        assert_eq!(keymap.bind("enter"), Action::Submit);
        assert_eq!(keymap.bind("ctrl+x"), Action::Unknown);
        assert_eq!(keymap.bind_leader("n"), Action::SessionNew);
    }

    #[test]
    fn applies_ts_overrides() {
        let mut keymap = Keymap::default();
        keymap.apply_overrides(&[
            ("command.palette.show".to_owned(), "<leader>p".to_owned()),
            ("session.delete".to_owned(), "none".to_owned()),
        ]);
        assert_eq!(keymap.bind("ctrl+p"), Action::Unknown);
        assert_eq!(keymap.bind("leader+p"), Action::Palette);
        assert_eq!(keymap.bind("ctrl+d"), Action::Diff);
    }

    #[test]
    fn maps_ts_command_names() {
        assert_eq!(action_from_name("session.tab.next"), Some(Action::NextTab));
        assert_eq!(action_from_name("does.not.exist"), None);
    }
}

/// Fuzzy search normalization: fold accents and case (DLG35).
pub fn normalize_fuzzy(value: &str) -> String {
    value
        .chars()
        .flat_map(|ch| ch.to_lowercase())
        .flat_map(|ch| {
            match ch {
                'à' | 'á' | 'â' | 'ã' | 'ä' => "a".chars().collect::<Vec<_>>(),
                'è' | 'é' | 'ê' | 'ë' => "e".chars().collect::<Vec<_>>(),
                'ì' | 'í' | 'î' | 'ï' => "i".chars().collect::<Vec<_>>(),
                'ò' | 'ó' | 'ô' | 'õ' | 'ö' => "o".chars().collect::<Vec<_>>(),
                'ù' | 'ú' | 'û' | 'ü' => "u".chars().collect::<Vec<_>>(),
                'ç' => "c".chars().collect::<Vec<_>>(),
                other => vec![other],
            }
        })
        .collect()
}

#[cfg(test)]
mod fuzzy_tests {
    use super::normalize_fuzzy;

    #[test]
    fn folds_accents_and_case() {
        assert_eq!(normalize_fuzzy("Élodie"), "elodie");
        assert_eq!(normalize_fuzzy("über"), "uber");
    }
}

pub fn fold(value: &str) -> String { normalize_fuzzy(value) }
