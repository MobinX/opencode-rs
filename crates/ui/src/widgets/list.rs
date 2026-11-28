//! Selectable list widget.
use crate::buffer::{Buffer, Rect};
use crate::style::Style;
use crate::theme::Theme;
use crate::widget::Widget;

#[derive(Clone, Debug)]
pub struct List<'a> {
    pub items: Vec<&'a str>,
    pub selected: usize,
    pub theme: Theme,
}

impl<'a> List<'a> {
    pub fn new(items: Vec<&'a str>) -> Self {
        Self { items, selected: 0, theme: Theme::default() }
    }
    pub fn selected(mut self, selected: usize) -> Self {
        self.selected = selected;
        self
    }
}

impl Widget for List<'_> {
    fn render(&self, buffer: &mut Buffer, area: Rect) {
        for (index, item) in self.items.iter().enumerate().take(area.height) {
            let style = if index == self.selected {
                Style::default().fg(self.theme.primary).bold()
            } else {
                Style::default().fg(self.theme.muted)
            };
            let marker = if index == self.selected { "> " } else { "  " };
            buffer.write(area.x, area.y + index, marker, style);
            buffer.write(area.x + 2, area.y + index, item, style);
        }
    }
}
