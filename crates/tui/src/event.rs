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
pub fn key_name(event: &crossterm::event::KeyEvent) -> String {
    use crossterm::event::{KeyCode, KeyModifiers};
    let name = match event.code {
        KeyCode::Enter => "enter".to_owned(),
        KeyCode::Backspace => "backspace".to_owned(),
        KeyCode::Delete => "delete".to_owned(),
        KeyCode::Left => "left".to_owned(),
        KeyCode::Right => "right".to_owned(),
        KeyCode::Up => "up".to_owned(),
        KeyCode::Down => "down".to_owned(),
        KeyCode::Home => "home".to_owned(),
        KeyCode::End => "end".to_owned(),
        KeyCode::Tab => "tab".to_owned(),
        KeyCode::Esc => "esc".to_owned(),
        KeyCode::Char(ch) => {
            if event.modifiers.contains(KeyModifiers::CONTROL) && ch.is_ascii_alphabetic() {
                format!("ctrl+{}", ch.to_ascii_lowercase())
            } else {
                return format!("char:{ch}");
            }
        }
        _ => "unknown".to_owned(),
    };
    name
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
