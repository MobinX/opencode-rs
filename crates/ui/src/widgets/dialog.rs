//! Modal dialog widget (confirmation, selection, help, permission).
use crate::buffer::{Buffer, Rect};
use crate::style::Style;
use crate::theme::Theme;
use crate::widget::Widget;

#[derive(Clone, Debug)]
pub struct Dialog<'a> {
    pub title: &'a str,
    pub body: Vec<&'a str>,
    pub footer: &'a str,
    pub theme: Theme,
}

impl<'a> Dialog<'a> {
    pub fn new(title: &'a str) -> Self {
        Self { title, body: Vec::new(), footer: "esc: close", theme: Theme::default() }
    }
    pub fn body(mut self, body: Vec<&'a str>) -> Self {
        self.body = body;
        self
    }
    pub fn footer(mut self, footer: &'a str) -> Self {
        self.footer = footer;
        self
    }
}

impl Widget for Dialog<'_> {
    fn render(&self, buffer: &mut Buffer, area: Rect) {
        let title_style = Style::default().fg(self.theme.primary).bold();
        buffer.fill(area, ' ', Style::default().bg(self.theme.background));
        buffer.write(area.x + 1, area.y, &format!("╭─ {} ", self.title), title_style);
        buffer.write(area.x + area.width.saturating_sub(2), area.y, "─╮", title_style);
        for (index, line) in self.body.iter().enumerate().take(area.height.saturating_sub(3)) {
            buffer.write(area.x + 2, area.y + 1 + index, line, Style::default().fg(self.theme.text));
        }
        let bottom = area.y + area.height.saturating_sub(1);
        buffer.fill(Rect::new(area.x, bottom, area.width, 1), '─', Style::default().fg(self.theme.muted));
        buffer.write(area.x + 1, bottom, self.footer, Style::default().fg(self.theme.accent));
    }
}
