//! Styling primitives for the native renderer.

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Color {
    Reset,
    Black,
    Red,
    Green,
    Yellow,
    Blue,
    Magenta,
    Cyan,
    White,
    Gray,
    BrightRed,
    BrightGreen,
    BrightYellow,
    BrightBlue,
    BrightCyan,
}

impl Color {
    pub fn ansi(self) -> &'static str {
        match self {
            Color::Reset => "\x1b[0m",
            Color::Black => "\x1b[30m",
            Color::Red => "\x1b[31m",
            Color::Green => "\x1b[32m",
            Color::Yellow => "\x1b[33m",
            Color::Blue => "\x1b[34m",
            Color::Magenta => "\x1b[35m",
            Color::Cyan => "\x1b[36m",
            Color::White => "\x1b[37m",
            Color::Gray => "\x1b[90m",
            Color::BrightRed => "\x1b[91m",
            Color::BrightGreen => "\x1b[92m",
            Color::BrightYellow => "\x1b[93m",
            Color::BrightBlue => "\x1b[94m",
            Color::BrightCyan => "\x1b[96m",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Style {
    pub fg: Option<Color>,
    pub bg: Option<Color>,
    pub bold: bool,
    pub dim: bool,
    pub underline: bool,
    pub link: Option<&'static str>,
}

impl Style {
    pub fn fg(mut self, color: Color) -> Self {
        self.fg = Some(color);
        self
    }

    pub fn bg(mut self, color: Color) -> Self {
        self.bg = Some(color);
        self
    }

    pub fn bold(mut self) -> Self {
        self.bold = true;
        self
    }

    pub fn dim(mut self) -> Self {
        self.dim = true;
        self
    }

    pub fn underline(mut self) -> Self {
        self.underline = true;
        self
    }

    pub fn link(mut self, url: &'static str) -> Self {
        self.link = Some(url);
        self
    }

    pub fn ansi(self) -> String {
        let mut out = String::from("\x1b[0m");
        if let Some(color) = self.fg {
            out.push_str(color.ansi());
        }
        if let Some(color) = self.bg {
            out.push_str(match color {
                Color::Red => "\x1b[41m",
                Color::Green => "\x1b[42m",
                Color::Yellow => "\x1b[43m",
                Color::Blue => "\x1b[44m",
                Color::Cyan => "\x1b[46m",
                Color::White => "\x1b[47m",
                _ => "\x1b[40m",
            });
        }
        if self.bold {
            out.push_str("\x1b[1m");
        }
        if self.dim {
            out.push_str("\x1b[2m");
        }
        if self.underline {
            out.push_str("\x1b[4m");
        }
        if let Some(url) = self.link {
            out.push_str(&format!("\x1b]8;;{url}\x1b\\"));
        }
        out
    }
}
