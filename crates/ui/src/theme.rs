//! Port of `packages/theme/**` — named themes with the same palette roles.

use crate::style::Color;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Theme {
    pub name: String,
    pub primary: Color,
    pub secondary: Color,
    pub accent: Color,
    pub error: Color,
    pub success: Color,
    pub warning: Color,
    pub muted: Color,
    pub text: Color,
    pub background: Color,
}

impl Default for Theme {
    fn default() -> Self {
        Self::load("opencode")
    }
}

impl Theme {
    pub fn load(name: &str) -> Self {
        match name {
            "catppuccin" => Self {
                name: name.to_owned(),
                primary: Color::Magenta,
                secondary: Color::Blue,
                accent: Color::Cyan,
                error: Color::Red,
                success: Color::Green,
                warning: Color::Yellow,
                muted: Color::Gray,
                text: Color::White,
                background: Color::Black,
            },
            "gruvbox" => Self {
                name: name.to_owned(),
                primary: Color::Yellow,
                secondary: Color::Blue,
                accent: Color::Green,
                error: Color::BrightRed,
                success: Color::Green,
                warning: Color::Yellow,
                muted: Color::Gray,
                text: Color::White,
                background: Color::Black,
            },
            _ => Self {
                name: "opencode".to_owned(),
                primary: Color::Cyan,
                secondary: Color::Blue,
                accent: Color::Magenta,
                error: Color::BrightRed,
                success: Color::BrightGreen,
                warning: Color::BrightYellow,
                muted: Color::Gray,
                text: Color::White,
                background: Color::Black,
            },
        }
    }

    pub fn names() -> Vec<&'static str> {
        vec!["opencode", "catppuccin", "gruvbox"]
    }
}


/// Load a user theme with a safe fallback to the built-in theme (U01, H05).
pub fn safe_load(name: &str) -> Theme {
    if Theme::names().contains(&name) {
        Theme::load(name)
    } else {
        Theme::load("opencode")
    }
}

/// Color depth: GNU screen stays at 256 colors even with truecolor (OT1967).
pub fn color_depth(term: &str, colorterm: &str) -> u32 {
    if term.starts_with("screen") {
        256
    } else if colorterm.eq_ignore_ascii_case("truecolor") {
        16_777_216
    } else {
        256
    }
}

#[cfg(test)]
mod tests {
    use super::{color_depth, safe_load, Theme};

    #[test]
    fn broken_themes_fall_back() {
        assert_eq!(safe_load("does-not-exist").name, "opencode");
        assert_eq!(safe_load("catppuccin").name, "catppuccin");
        assert_eq!(Theme::names().len(), 3);
    }

    #[test]
    fn screen_stays_256_colors() {
        assert_eq!(color_depth("screen-256color", "truecolor"), 256);
        assert_eq!(color_depth("xterm-256color", "truecolor"), 16_777_216);
    }
}
