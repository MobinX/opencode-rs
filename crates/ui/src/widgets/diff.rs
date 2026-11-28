//! File diff review widget.
use crate::buffer::{Buffer, Rect};
use crate::highlight;
use crate::style::{Color, Style};
use crate::theme::Theme;
use crate::widget::Widget;

#[derive(Clone, Debug)]
pub struct DiffView<'a> {
    pub diff: &'a str,
    pub theme: Theme,
}

impl<'a> DiffView<'a> {
    pub fn new(diff: &'a str) -> Self {
        Self { diff, theme: Theme::default() }
    }
}

impl Widget for DiffView<'_> {
    fn render(&self, buffer: &mut Buffer, area: Rect) {
        let mut language = "text";
        for (index, line) in self.diff.lines().enumerate().take(area.height) {
            if let Some(path) = line.strip_prefix("+++ b/") {
                language = highlight::language_for_path(path);
            }
            let style = if line.starts_with('+') {
                Style::default().fg(Color::BrightGreen)
            } else if line.starts_with('-') {
                Style::default().fg(Color::BrightRed)
            } else if line.starts_with("@@") {
                Style::default().fg(Color::BrightCyan)
            } else {
                Style::default().fg(self.theme.muted)
            };
            if line.starts_with('+') || line.starts_with('-') || line.starts_with("@@") {
                buffer.write(area.x, area.y + index, line, style);
            } else {
                for span in highlight::highlight_with_language(line, language) {
                    let _ = buffer.write(area.x, area.y + index, &span.text, style);
                }
            }
        }
    }
}
