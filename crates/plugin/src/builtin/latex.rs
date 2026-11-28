//! Rust port of the built-in `latex` plugin.

use async_trait::async_trait;
use opencode_plugin_abi::{Error, Plugin, Registry, Tool};
use serde_json::{json, Value};

pub struct Latex;

#[async_trait]
impl Tool for Latex {
    fn name(&self) -> &str {
        "latex_render"
    }

    fn description(&self) -> String {
        "Render a LaTeX expression as a plain-text approximation.".to_owned()
    }

    fn input(&self) -> Value {
        json!({
            "type": "object",
            "properties": { "expression": { "type": "string" } },
            "required": ["expression"],
        })
    }

    async fn execute(&self, args: Value) -> Result<String, Error> {
        let expression = args
            .get("expression")
            .and_then(Value::as_str)
            .ok_or_else(|| Error::ToolFailure("missing expression".to_owned()))?;
        Ok(expression
            .replace("\\frac", " / ")
            .replace("\\sqrt", "sqrt")
            .replace('$', ""))
    }
}

impl Plugin for Latex {
    fn id(&self) -> &str {
        "opencode.plugin.latex"
    }

    fn name(&self) -> &str {
        "latex"
    }

    fn register(&self, registry: &mut Registry) {
        registry.register(std::sync::Arc::new(Latex));
    }
}


/// Strip a leading blank row before a formula that opens a message (F13).
pub fn trim_leading_row(input: &str) -> &str {
    input.trim_start_matches(['\n', '\r'])
}

fn expand_frac(input: &str) -> String {
    let mut out = input.to_owned();
    while let Some(start) = out.find("\\frac{") {
        let numerator_start = start + 6;
        let Some(a_end) = out[numerator_start..].find('}') else { break };
        let a_end = numerator_start + a_end;
        let denominator_start = a_end + 1;
        if out.get(denominator_start..denominator_start + 1) != Some("{") {
            break;
        }
        let b_start = denominator_start + 1;
        let Some(b_end) = out[b_start..].find('}') else { break };
        let b_end = b_start + b_end;
        let numerator = out[numerator_start..a_end].to_owned();
        let denominator = out[b_start..b_end].to_owned();
        out.replace_range(
            start..=b_end,
            &format!("{numerator} / {denominator}"),
        );
    }
    out
}

/// Render with explicit delimiter handling for edge inputs (F13).
pub fn render_edge(input: &str) -> String {
    let input = trim_leading_row(input);
    let inner = input
        .trim()
        .trim_start_matches("$")
        .trim_end_matches("$")
        .trim_start_matches("\\[")
        .trim_end_matches("\\]");
    if inner.is_empty() {
        return "(empty formula)".to_owned();
    }
    expand_frac(inner)
        .replace("\\frac", " / ")
        .replace("\\sqrt", "sqrt")
        .replace("\\cdot", "*")
        .replace("\\left", "")
        .replace("\\right", "")
}

#[cfg(test)]
mod tests {
    use super::{render_edge, trim_leading_row};

    #[test]
    fn handles_leading_rows_and_delimiters() {
        assert_eq!(trim_leading_row("\n\n$x$"), "$x$");
        assert_eq!(render_edge("\n\n\\frac{a}{b}"), "a / b");
        assert_eq!(render_edge("\\[x\\cdot y\\]"), "x* y");
        assert_eq!(render_edge("$$"), "(empty formula)");
    }
}


/// Inline math spans inside Markdown (P2).
pub fn inline_math(text: &str) -> Vec<(String, String)> {
    let mut spans = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find('$') {
        let after = &rest[start + 1..];
        if let Some(end) = after.find('$') {
            spans.push((rest[..start].to_owned(), render_edge(&after[..end])));
            rest = &after[end + 1..];
        } else {
            break;
        }
    }
    if !rest.is_empty() {
        spans.push((rest.to_owned(), String::new()));
    }
    spans
}

#[cfg(test)]
mod inline_tests {
    use super::inline_math;

    #[test]
    fn extracts_inline_math() {
        let spans = inline_math("hello $x+1$ world");
        assert_eq!(spans[0].0, "hello ");
        assert_eq!(spans[0].1, "x+1");
        assert_eq!(spans[1].0, " world");
    }
}


/// Approximate TeX layout dimensions for inline rendering (P2).
pub fn tex_layout(expression: &str) -> (usize, usize) {
    let rendered = render_edge(expression);
    (rendered.chars().count().max(1), 1)
}

#[cfg(test)]
mod layout_tests {
    use super::tex_layout;

    #[test]
    fn measures_inline_formula() {
        assert_eq!(tex_layout("x+1"), (3, 1));
    }
}
