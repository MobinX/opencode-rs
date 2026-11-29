//! Terminal events with a scriptable source for parity tests.

use std::collections::VecDeque;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Key(String),
    Char(char),
    Resize(usize, usize),
    Mouse { x: usize, y: usize, action: String },
    Tick,
}

pub trait EventSource: Send {
    fn next_event(&mut self) -> Option<Event>;
}

/// A deterministic event source used by scripted UI tests.
#[derive(Default)]
pub struct ScriptedSource {
    events: VecDeque<Event>,
}

impl ScriptedSource {
    pub fn new(events: Vec<Event>) -> Self {
        Self {
            events: events.into(),
        }
    }
}

impl EventSource for ScriptedSource {
    fn next_event(&mut self) -> Option<Event> {
        self.events.pop_front()
    }
}

/// Map a crossterm key event to the same names as the TS keymap.
///
/// Modifier prefixes matter: TS distinguishes plain Enter (submit) from
/// Shift/Alt/Ctrl+Enter (newline), and Ctrl+C clears the prompt before it
/// quits. Keeping the modifiers in the name lets the keymap express both.
pub fn key_name(event: &crossterm::event::KeyEvent) -> String {
    use crossterm::event::{KeyCode, KeyModifiers};
    let mut parts = Vec::new();
    if event.modifiers.contains(KeyModifiers::CONTROL) {
        parts.push("ctrl");
    }
    if event.modifiers.contains(KeyModifiers::SHIFT) {
        parts.push("shift");
    }
    if event.modifiers.contains(KeyModifiers::ALT) {
        parts.push("alt");
    }
    if event.modifiers.contains(KeyModifiers::SUPER) {
        parts.push("super");
    }
    let base = match event.code {
        KeyCode::Enter => "enter",
        KeyCode::Backspace => "backspace",
        KeyCode::Delete => "delete",
        KeyCode::Left => "left",
        KeyCode::Right => "right",
        KeyCode::Up => "up",
        KeyCode::Down => "down",
        KeyCode::Home => "home",
        KeyCode::End => "end",
        KeyCode::Tab => "tab",
        KeyCode::BackTab => "shift+tab",
        KeyCode::Esc => "esc",
        KeyCode::PageUp => "pageup",
        KeyCode::PageDown => "pagedown",
        KeyCode::Insert => "insert",
        KeyCode::F(n) => return format!("f{n}"),
        KeyCode::Char(ch) => {
            if event.modifiers.contains(KeyModifiers::CONTROL) && ch.is_ascii_alphabetic() {
                return format!("ctrl+{}", ch.to_ascii_lowercase());
            }
            if event.modifiers.contains(KeyModifiers::SHIFT) && ch.is_ascii_uppercase() {
                // Shift+letter is an ordinary typed character, not a distinct
                // binding; the TUI receives it through Event::Char.
                return format!("char:{}", ch.to_ascii_lowercase());
            }
            return format!("char:{ch}");
        }
        _ => "unknown",
    };
    if parts.is_empty() {
        base.to_owned()
    } else {
        parts.push(base);
        parts.join("+")
    }
}

#[cfg(test)]
mod tests {
    use super::key_name;
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    #[test]
    fn keeps_modifiers() {
        let plain = KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE);
        assert_eq!(key_name(&plain), "enter");
        let shift = KeyEvent::new(KeyCode::Enter, KeyModifiers::SHIFT);
        assert_eq!(key_name(&shift), "shift+enter");
        let ctrl = KeyEvent::new(KeyCode::Char('p'), KeyModifiers::CONTROL);
        assert_eq!(key_name(&ctrl), "ctrl+p");
    }
}

/// Real terminal event source backed by crossterm.
pub struct TerminalSource;

impl EventSource for TerminalSource {
    fn next_event(&mut self) -> Option<Event> {
        if crossterm::event::poll(std::time::Duration::from_millis(30)).ok()? {
            crossterm::event::read().ok().map(crate::app::from_crossterm)
        } else {
            None
        }
    }
}
