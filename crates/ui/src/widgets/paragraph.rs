//! Wrapped text paragraph widget.
use crate::buffer::{Buffer, Rect};
use crate::style::Style;
use crate::widget::Widget;
use unicode_width::UnicodeWidthChar;

#[derive(Clone, Debug)]
pub struct Paragraph<'a> {
    pub text: &'a str,
    pub style: Style,
}

impl<'a> Paragraph<'a> {
    pub fn new(text: &'a str) -> Self {
        Self { text, style: Style::default() }
    }
    pub fn style(mut self, style: Style) -> Self {
        self.style = style;
        self
    }
}

impl Widget for Paragraph<'_> {
    fn render(&self, buffer: &mut Buffer, area: Rect) {
        let mut row = 0;
        let mut column = 0;
        for line in self.text.lines() {
            for ch in line.chars() {
                let width = ch.width().unwrap_or(1);
                if column + width > area.width {
                    row += 1;
                    column = 0;
                }
                if row >= area.height { return; }
                buffer.put(area.x + column, area.y + row, ch, self.style);
                column += width;
            }
            row += 1;
            column = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Paragraph;
    use crate::buffer::{Buffer, Rect};
    use crate::widget::Widget;

    #[test]
    fn wraps_at_area_width() {
        let mut buffer = Buffer::new(5, 3);
        buffer.fill(Rect::new(0, 0, 5, 3), ' ', crate::style::Style::default());
        Paragraph::new("abcdef").render(&mut buffer, Rect::new(0, 0, 5, 3));
        assert_eq!(buffer.to_plain(), "abcde\nf\n\n");
    }
}
