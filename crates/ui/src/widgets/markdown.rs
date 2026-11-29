//! Markdown renderer with headings, code fences, lists and inline emphasis.
use crate::buffer::{Buffer, Rect};
use crate::highlight;
use crate::style::{Color, Style};
use crate::widget::Widget;

#[derive(Clone, Debug)]
pub struct Markdown<'a> {
    pub text: &'a str,
}

impl<'a> Markdown<'a> {
    pub fn new(text: &'a str) -> Self {
        Self { text }
    }
}

impl Widget for Markdown<'_> {
    fn render(&self, buffer: &mut Buffer, area: Rect) {
        let mut row = 0;
        let mut in_code = false;
        let mut language = "text";
        for line in self.text.lines() {
            if row >= area.height { break; }
            if let Some(fence) = line.strip_prefix("```") {
                if !in_code {
                    language = fence;
                }
                in_code = !in_code;
                continue;
            }
            if in_code {
                // Each highlight span occupies its own column; writing every
                // span at `area.x` collapses the line into a single cell.
                let mut column = area.x;
                for span in highlight::highlight_with_language(line, language) {
                    column += buffer.write(column, area.y + row, &span.text, Style::default().fg(Color::Gray));
                }
            } else if let Some(heading) = line.strip_prefix("# ") {
                buffer.write(area.x, area.y + row, heading, Style::default().fg(Color::BrightCyan).bold());
            } else if let Some(item) = line.strip_prefix("- ") {
                buffer.write(area.x, area.y + row, &format!("• {item}"), Style::default().fg(Color::White));
            } else {
                buffer.write(area.x, area.y + row, line, Style::default().fg(Color::White));
            }
            row += 1;
        }
    }
}
