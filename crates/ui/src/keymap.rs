//! Port of `packages/tui/src/keymap/**`.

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
    Unknown,
}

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
}

#[cfg(test)]
mod tests {
    use super::{Action, Keymap};

    #[test]
    fn resolves_key_names() {
        let keymap = Keymap::default();
        assert_eq!(keymap.bind("ctrl+c"), Action::Quit);
        assert_eq!(keymap.bind("enter"), Action::Submit);
        assert_eq!(keymap.bind("ctrl+x"), Action::Unknown);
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
