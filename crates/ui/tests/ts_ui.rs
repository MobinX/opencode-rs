//! Compare a real TypeScript TUI cell fixture with the Rust widget output.

use opencode_ui::buffer::{Buffer, Rect};
use opencode_ui::style::Style;
use opencode_ui::widgets::{Markdown, StatusBar};
use opencode_ui::widget::Widget;
use serde_json::Value;

fn fixture() -> Value {
    serde_json::from_str(include_str!("../parity/home-footer-counts.json")).unwrap()
}

#[test]
fn status_bar_matches_typescript_fixture_line() {
    let expected = fixture()["lines"][20][0]
        .as_str()
        .unwrap()
        .to_owned();
    let mut buffer = Buffer::new(100, 30);
    buffer.fill(Rect::new(0, 0, 100, 30), ' ', Style::default());
    StatusBar::new(
        "/tmp/opencode/packages/tui:main",
        "shift+tab agents  ctrl+p commands",
    )
    .render(&mut buffer, Rect::new(12, 20, 77, 1));
    let actual: String = (0..100)
        .map(|x| buffer.cells[20 * 100 + x].ch)
        .collect();
    assert_eq!(actual, expected);
}

#[test]
fn code_fence_spans_advance_columns() {
    let mut buffer = Buffer::new(40, 4);
    Markdown::new("```rust\nfn main() {}\n```").render(&mut buffer, Rect::new(0, 0, 40, 4));
    let rendered: String = (0..40).map(|x| buffer.cells[x].ch).collect();
    assert!(rendered.contains("fn"), "got {rendered:?}");
    assert!(!rendered.trim_start().starts_with("fmain"), "spans collapsed: {rendered:?}");
}

#[test]
fn second_status_bar_line_matches_typescript_fixture() {
    let expected = fixture()["lines"][28][0].as_str().unwrap().to_owned();
    let mut buffer = Buffer::new(100, 30);
    buffer.fill(Rect::new(0, 0, 100, 30), ' ', Style::default());
    StatusBar::new("⊙ 2 MCP /mcps", "test").render(&mut buffer, Rect::new(1, 28, 98, 1));
    let actual: String = (0..100).map(|x| buffer.cells[28 * 100 + x].ch).collect();
    assert_eq!(actual, expected);
}
