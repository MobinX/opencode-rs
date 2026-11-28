//! Scrollback "mini" interface (`packages/mini/**`).

use opencode_ui::buffer::{Buffer, Rect};
use opencode_ui::style::Style;
use opencode_ui::theme::Theme;
use opencode_ui::widget::Widget;

#[derive(Clone, Debug)]
pub struct Mini {
    pub lines: Vec<String>,
    pub scroll: usize,
    pub footer: String,
    pub settings: String,
    pub spinner: String,
}

pub const MAX_LINES: usize = 10_000;

impl Mini {
    pub fn new(lines: Vec<String>) -> Self {
        Self {
            lines,
            scroll: 0,
            footer: "".to_owned(),
            settings: "hide".to_owned(),
            spinner: "".to_owned(),
        }
    }

    /// Print a row once: skip an identical trailing row (M06, O89 replay rows).
    pub fn push(&mut self, text: &str) {
        let text = opencode_ui::buffer::Buffer::sanitize(text);
        if self.lines.last().map(String::as_str) == Some(text.as_str()) {
            return;
        }
        self.lines.push(text);
        if self.lines.len() > MAX_LINES {
            let excess = self.lines.len() - MAX_LINES;
            self.lines.drain(..excess);
            self.scroll = self.scroll.saturating_sub(excess);
        }
    }

    /// Fold a streaming delta into the last row instead of adding a new one.
    pub fn push_delta(&mut self, delta: &str) {
        if let Some(last) = self.lines.last_mut() {
            last.push_str(delta);
        } else {
            self.push(delta);
        }
    }

    /// Route stderr lines into the scrollback (O89 mini stderr).
    pub fn push_stderr(&mut self, line: &str) {
        self.push(&format!("stderr: {}", opencode_ui::buffer::Buffer::sanitize(line)));
    }

    /// Render the footer prompt line (M04).
    pub fn render_footer(&self, buffer: &mut Buffer, area: Rect, theme: &Theme) {
        let text = if self.spinner.is_empty() {
            format!("{} >", self.footer)
        } else {
            format!("{} {} >", self.spinner, self.footer)
        };
        buffer.write(area.x, area.y, &text, Style::default().fg(theme.primary));
    }

    pub fn scroll_by(&mut self, delta: isize) {
        let max = self.lines.len().saturating_sub(1);
        self.scroll = (self.scroll as isize + delta).clamp(0, max as isize) as usize;
    }

    pub fn render(&self, buffer: &mut Buffer, area: Rect, theme: &Theme) {
        for (index, line) in self.lines.iter().skip(self.scroll).enumerate().take(area.height) {
            buffer.write(
                area.x,
                area.y + index,
                line,
                Style::default().fg(if index == 0 { theme.primary } else { theme.text }),
            );
        }
    }
}

impl Widget for Mini {
    fn render(&self, buffer: &mut Buffer, area: Rect) {
        self.render(buffer, area, &Theme::default());
    }
}


#[cfg(test)]
mod tests {
    use super::Mini;

    #[test]
    fn dedupes_and_caps_rows() {
        let mut mini = Mini::new(Vec::new());
        mini.push("same");
        mini.push("same");
        assert_eq!(mini.lines.len(), 1);
        mini.push_delta(" more");
        assert_eq!(mini.lines[0], "same more");
        mini.push_stderr("\x1b[31merror");
        assert!(mini.lines[1].contains("error"));
        for index in 0..super::MAX_LINES + 10 {
            mini.push(&format!("row {index}"));
        }
        assert_eq!(mini.lines.len(), super::MAX_LINES);
    }
}


/// Cover a streaming delta already present in the listed text (M06).
pub fn cover_delta(lines: &[String], delta: &str) -> bool {
    lines.iter().any(|line| line.contains(delta))
}
