//! Status bar with OSC 8 links.
use crate::buffer::{Buffer, Rect};
use crate::style::Style;
use crate::theme::Theme;
use crate::widget::Widget;

#[derive(Clone, Debug)]
pub struct StatusBar<'a> {
    pub left: &'a str,
    pub right: &'a str,
    pub theme: Theme,
}

impl<'a> StatusBar<'a> {
    pub fn new(left: &'a str, right: &'a str) -> Self {
        Self { left, right, theme: Theme::default() }
    }
}

impl Widget for StatusBar<'_> {
    fn render(&self, buffer: &mut Buffer, area: Rect) {
        let style = Style::default().fg(self.theme.primary).bg(self.theme.background);
        buffer.fill(area, ' ', style);
        buffer.write(area.x + 1, area.y, self.left, style);
        let x = area.x + area.width.saturating_sub(self.right.len() + 1);
        buffer.write(x, area.y, self.right, style);
    }
}
