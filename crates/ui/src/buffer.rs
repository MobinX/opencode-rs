//! A terminal cell buffer with width-aware writes and ANSI/plain rendering.

use crate::style::{Color, Style};
use unicode_width::UnicodeWidthChar;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Cell {
    pub ch: char,
    pub style: Style,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
}

impl Rect {
    pub fn new(x: usize, y: usize, width: usize, height: usize) -> Self {
        Self { x, y, width, height }
    }

    pub fn inner(&self, margin: usize) -> Self {
        Self {
            x: self.x + margin,
            y: self.y + margin,
            width: self.width.saturating_sub(margin * 2),
            height: self.height.saturating_sub(margin * 2),
        }
    }
}

#[derive(Clone, Debug)]
pub struct Buffer {
    pub width: usize,
    pub height: usize,
    pub cells: Vec<Cell>,
}

impl Buffer {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            cells: vec![Cell::default(); width * height],
        }
    }

    pub fn clear(&mut self) {
        self.cells.fill(Cell::default());
    }

    pub fn put(&mut self, x: usize, y: usize, ch: char, style: Style) {
        if x < self.width && y < self.height {
            self.cells[y * self.width + x] = Cell { ch, style };
        }
    }

    /// Remove control characters from untrusted text before it reaches the terminal.
    pub fn sanitize(text: &str) -> String {
        text.chars()
            .filter(|ch| !ch.is_control() || matches!(ch, '\n' | '\t'))
            .collect()
    }

    pub fn write(&mut self, x: usize, y: usize, text: &str, style: Style) -> usize {
        let mut column = x;
        let clean = Self::sanitize(text);
        for ch in clean.chars() {
            let width = ch.width().unwrap_or(0).max(1);
            for offset in 0..width.min(self.width.saturating_sub(column)) {
                self.put(column + offset, y, if offset == 0 { ch } else { ' ' }, style);
            }
            column += width;
            if column >= self.width {
                break;
            }
        }
        column.saturating_sub(x)
    }

    pub fn fill(&mut self, rect: Rect, ch: char, style: Style) {
        for y in rect.y..(rect.y + rect.height).min(self.height) {
            for x in rect.x..(rect.x + rect.width).min(self.width) {
                self.put(x, y, ch, style);
            }
        }
    }

    /// Plain text rendering (used by snapshot fixtures).
    pub fn to_plain(&self) -> String {
        let mut out = String::new();
        for y in 0..self.height {
            for x in 0..self.width {
                out.push(self.cells[y * self.width + x].ch);
            }
            while out.ends_with(' ') {
                out.pop();
            }
            out.push('\n');
        }
        out
    }

    /// ANSI rendering for real terminals, including OSC 8 hyperlinks.
    pub fn to_ansi(&self) -> String {
        let mut out = String::new();
        let mut previous = Style::default();
        for y in 0..self.height {
            for x in 0..self.width {
                let cell = self.cells[y * self.width + x];
                if cell.style != previous {
                    out.push_str(&cell.style.ansi());
                    previous = cell.style;
                }
                out.push(cell.ch);
            }
            out.push_str("\x1b[0m\n");
            previous = Style::default();
        }
        out
    }

    pub fn set_link(&mut self, x: usize, y: usize, url: &'static str) {
        if x < self.width && y < self.height {
            let index = y * self.width + x;
            self.cells[index].style.link = Some(url);
        }
    }

    pub fn fg_at(&self, x: usize, y: usize) -> Option<Color> {
        self.cells.get(y * self.width + x).and_then(|cell| cell.style.fg)
    }
}


#[cfg(test)]
mod tests {
    use super::Buffer;

    #[test]
    fn sanitizes_control_characters() {
        assert_eq!(Buffer::sanitize("hello\x1b[31m\nworld"), "hello[31m\nworld");
    }
}
