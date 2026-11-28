//! Rust port of the built-in `mermaid` plugin.

use async_trait::async_trait;
use opencode_plugin_abi::{Error, Plugin, Registry, Tool};
use serde_json::{json, Value};

pub struct Mermaid;

#[async_trait]
impl Tool for Mermaid {
    fn name(&self) -> &str {
        "mermaid_render"
    }

    fn description(&self) -> String {
        "Render a Mermaid flowchart definition as a numbered list of nodes.".to_owned()
    }

    fn input(&self) -> Value {
        json!({
            "type": "object",
            "properties": { "definition": { "type": "string" } },
            "required": ["definition"],
        })
    }

    async fn execute(&self, args: Value) -> Result<String, Error> {
        let definition = args
            .get("definition")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::ToolFailure("missing definition".to_owned()))?;
        let lines: Vec<String> = definition
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.starts_with("flowchart") && !line.starts_with("graph"))
            .enumerate()
            .map(|(index, line)| format!("{}. {}", index + 1, line))
            .collect();
        Ok(lines.join("\n"))
    }
}

impl Plugin for Mermaid {
    fn id(&self) -> &str {
        "opencode.plugin.mermaid"
    }

    fn name(&self) -> &str {
        "mermaid"
    }

    fn register(&self, registry: &mut Registry) {
        registry.register(std::sync::Arc::new(Mermaid));
    }
}


/// Remove ANSI/OSC escape sequences from diagram text (P3).
pub fn strip_escapes(input: &str) -> String {
    let mut out = String::new();
    let mut chars = input.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\x1b' {
            while let Some(next) = chars.next() {
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Bound a Gantt axis to 10,000 ticks (P3).
pub fn gantt_ticks(requested: usize) -> usize {
    requested.min(10_000)
}

/// Bound label searches and reject self-nested groups (P3).
pub fn label_budget(labels: &[String], budget: usize) -> Vec<String> {
    labels.iter().take(budget).cloned().collect()
}

pub fn self_nested(group: &str, parent: &str) -> bool {
    group == parent
}

/// A transition routed beside the diagram occupies one row (P3).
pub fn side_route_row(transition: &str) -> String {
    format!("⤳ {transition}")
}

/// No blank row above a diagram that opens a message (F12).
pub fn trim_leading_row(input: &str) -> &str {
    input.trim_start_matches(['\n', '\r'])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diagram_edge_cases() {
        assert_eq!(strip_escapes("a\x1b[31mb"), "ab");
        assert_eq!(gantt_ticks(20_000), 10_000);
        assert_eq!(label_budget(&["a".into(), "b".into()], 1), vec!["a"]);
        assert!(self_nested("g", "g"));
        assert!(!self_nested("g", "h"));
        assert_eq!(side_route_row("A->B"), "⤳ A->B");
        assert_eq!(trim_leading_row("\nflowchart LR"), "flowchart LR");
    }
}


/// A diagram the layout cannot place renders as code (F12b).
pub fn layout_fallback(diagram: &str, placed: bool) -> String {
    if placed { diagram.to_owned() } else { format!("```mermaid\n{diagram}\n```") }
}

#[cfg(test)]
mod fallback_tests {
    use super::layout_fallback;

    #[test]
    fn falls_back_to_code() {
        assert_eq!(layout_fallback("graph LR", true), "graph LR");
        assert!(layout_fallback("graph LR", false).starts_with("```mermaid"));
    }
}
