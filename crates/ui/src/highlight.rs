//! Syntax highlighting backed by tree-sitter grammars (`packages/tui/src/parsers-config.ts`).
//! Regex highlighting remains as a fallback for languages without a grammar.

use crate::style::{Color, Style};
use regex::Regex;
use streaming_iterator::StreamingIterator;
use tree_sitter::{Language, Parser};

#[derive(Clone, Debug)]
pub struct Span {
    pub text: String,
    pub style: Style,
}

fn grammar(name: &str) -> Option<(Language, &'static str)> {
    match name {
        "rs" | "rust" => Some((tree_sitter_rust::LANGUAGE.into(), tree_sitter_rust::HIGHLIGHTS_QUERY)),
        "js" | "javascript" | "mjs" | "cjs" => Some((tree_sitter_javascript::LANGUAGE.into(), tree_sitter_javascript::HIGHLIGHT_QUERY)),
        "ts" | "typescript" => Some((tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(), tree_sitter_typescript::HIGHLIGHTS_QUERY)),
        "tsx" => Some((tree_sitter_typescript::LANGUAGE_TSX.into(), tree_sitter_typescript::HIGHLIGHTS_QUERY)),
        "json" | "jsonc" => Some((tree_sitter_json::LANGUAGE.into(), tree_sitter_json::HIGHLIGHTS_QUERY)),
        "sh" | "bash" | "shell" => Some((tree_sitter_bash::LANGUAGE.into(), tree_sitter_bash::HIGHLIGHT_QUERY)),
        "py" | "python" => Some((tree_sitter_python::LANGUAGE.into(), tree_sitter_python::HIGHLIGHTS_QUERY)),
        "go" | "golang" => Some((tree_sitter_go::LANGUAGE.into(), tree_sitter_go::HIGHLIGHTS_QUERY)),
        "java" => Some((tree_sitter_java::LANGUAGE.into(), tree_sitter_java::HIGHLIGHTS_QUERY)),
        "c" | "h" => Some((tree_sitter_c::LANGUAGE.into(), tree_sitter_c::HIGHLIGHT_QUERY)),
        "cpp" | "cc" | "cxx" | "hpp" => Some((tree_sitter_cpp::LANGUAGE.into(), tree_sitter_cpp::HIGHLIGHT_QUERY)),
        "css" => Some((tree_sitter_css::LANGUAGE.into(), tree_sitter_css::HIGHLIGHTS_QUERY)),
        "html" | "htm" => Some((tree_sitter_html::LANGUAGE.into(), tree_sitter_html::HIGHLIGHTS_QUERY)),
        "yaml" | "yml" => Some((tree_sitter_yaml::LANGUAGE.into(), tree_sitter_yaml::HIGHLIGHTS_QUERY)),
        "toml" => Some((tree_sitter_toml_ng::LANGUAGE.into(), tree_sitter_toml_ng::HIGHLIGHTS_QUERY)),
        "lua" => Some((tree_sitter_lua::LANGUAGE.into(), tree_sitter_lua::HIGHLIGHTS_QUERY)),
        "rb" | "ruby" => Some((tree_sitter_ruby::LANGUAGE.into(), tree_sitter_ruby::HIGHLIGHTS_QUERY)),
        "php" => Some((tree_sitter_php::LANGUAGE_PHP.into(), tree_sitter_php::HIGHLIGHTS_QUERY)),
        "md" | "markdown" => Some((tree_sitter_md::LANGUAGE.into(), tree_sitter_md::HIGHLIGHT_QUERY_BLOCK)),
        _ => None,
    }
}

fn color_for_capture(name: &str) -> Option<Color> {
    match name {
        "keyword" | "modifier" | "control" | "conditional" | "repeat" => Some(Color::Magenta),
        "comment" | "comment.documentation" => Some(Color::Gray),
        "string" | "string.special" | "constant.character" => Some(Color::Green),
        "number" | "constant.numeric" => Some(Color::Yellow),
        "function" | "function.method" | "constructor" => Some(Color::BrightBlue),
        "type" | "type.builtin" | "class" | "struct" | "enum" => Some(Color::BrightCyan),
        "variable" | "variable.parameter" | "property" => Some(Color::White),
        _ => None,
    }
}

/// Highlight with a tree-sitter grammar and its upstream `highlights.scm` queries.
/// Falls back to regex highlighting for unknown languages.
pub fn highlight_with_language(source: &str, name: &str) -> Vec<Span> {
    let Some((language, query_source)) = grammar(name) else {
        return highlight(source);
    };
    let Ok(query) = tree_sitter::Query::new(&language, query_source) else {
        return highlight(source);
    };
    let mut parser = Parser::new();
    if parser.set_language(&language).is_err() {
        return highlight(source);
    }
    let Some(tree) = parser.parse(source, None) else {
        return highlight(source);
    };
    let mut cursor = tree_sitter::QueryCursor::new();
    let mut regions: Vec<(usize, usize, Color)> = Vec::new();
    let mut matches = cursor.captures(&query, tree.root_node(), source.as_bytes());
    while let Some((matched, _)) = matches.next() {
        for capture in matched.captures {
            let capture_name = query.capture_names()[capture.index as usize];
            if let Some(color) = color_for_capture(capture_name) {
                let node = capture.node;
                regions.push((node.start_byte(), node.end_byte(), color));
            }
        }
    }
    regions.sort_by_key(|region| (region.0, std::cmp::Reverse(region.1)));
    let mut spans = Vec::new();
    let mut last = 0;
    for (start, end, color) in regions {
        if start < last || end > source.len() {
            continue;
        }
        if start > last {
            spans.push(Span {
                text: source[last..start].to_owned(),
                style: Style::default(),
            });
        }
        spans.push(Span {
            text: source[start..end].to_owned(),
            style: Style::default().fg(color),
        });
        last = end;
    }
    if last < source.len() {
        spans.push(Span {
            text: source[last..].to_owned(),
            style: Style::default(),
        });
    }
    spans
}

/// Regex fallback used when no tree-sitter grammar is available.
pub fn highlight(line: &str) -> Vec<Span> {
    let keywords = Regex::new(r"\b(fn|let|pub|struct|impl|enum|const|if|else|for|while|match|use|mod|async|await|return|class|def|import|export|function|true|false|null|None|Some)\b").unwrap();
    let strings = Regex::new(r#""[^"]*"|'[^']*'"#).unwrap();
    let comments = Regex::new(r"//.*|#.*").unwrap();
    let numbers = Regex::new(r"\b\d+(\.\d+)?\b").unwrap();

    let mut spans = Vec::new();
    let mut cursor = 0;
    while cursor < line.len() {
        let mut best: Option<(usize, usize, Style)> = None;
        for (regex, color) in [
            (&comments, Color::Gray),
            (&strings, Color::Green),
            (&keywords, Color::Magenta),
            (&numbers, Color::Yellow),
        ] {
            if let Some(found) = regex.find_at(line, cursor) {
                if found.start() >= cursor && best.map_or(true, |(start, _, _)| found.start() < start) {
                    best = Some((found.start(), found.end(), Style::default().fg(color)));
                }
            }
        }
        match best {
            Some((start, end, style)) => {
                if start > cursor {
                    spans.push(Span {
                        text: line[cursor..start].to_owned(),
                        style: Style::default(),
                    });
                }
                spans.push(Span {
                    text: line[start..end].to_owned(),
                    style,
                });
                cursor = end;
            }
            None => {
                spans.push(Span {
                    text: line[cursor..].to_owned(),
                    style: Style::default(),
                });
                break;
            }
        }
    }
    spans
}

#[cfg(test)]
mod tests {
    use super::{highlight, highlight_with_language};
    use crate::style::Color;

    #[test]
    fn tree_sitter_highlights_rust_keywords() {
        let spans = highlight_with_language("fn main() {}", "rs");
        assert!(spans.iter().any(|span| span.text == "fn" && span.style.fg == Some(Color::Magenta)));
        assert_eq!(
            spans.iter().map(|span| span.text.as_str()).collect::<String>(),
            "fn main() {}"
        );
    }

    #[test]
    fn tree_sitter_highlights_strings_and_comments() {
        let spans = highlight_with_language("let x = \"hi\"; // note", "rust");
        assert!(spans.iter().any(|span| span.text == "\"hi\"" && span.style.fg == Some(Color::Green)));
        assert!(spans.iter().any(|span| span.text.contains("note") && span.style.fg == Some(Color::Gray)));
    }

    #[test]
    fn tree_sitter_supports_many_languages() {
        for (code, language) in [
            ("const x = 1;", "js"),
            ("const x: number = 1;", "ts"),
            ("{\"a\": 1}", "json"),
            ("echo hi", "bash"),
            ("def f(): pass", "py"),
            ("package main", "go"),
            ("public class A {}", "java"),
            ("int main() { return 0; }", "c"),
            ("int main() { return 0; }", "cpp"),
            ("a { color: red; }", "css"),
            ("<html></html>", "html"),
            ("key: value", "yaml"),
            ("key = 1", "toml"),
            ("local x = 1", "lua"),
            ("def f; end", "ruby"),
            ("<?php echo 1; ?>", "php"),
            ("# title", "md"),
        ] {
            let spans = highlight_with_language(code, language);
            assert!(!spans.is_empty(), "{language}");
            assert_eq!(spans.iter().map(|span| span.text.as_str()).collect::<String>(), code);
        }
    }

    #[test]
    fn regex_fallback_still_works() {
        let spans = highlight("let x = 1");
        assert!(spans.iter().any(|span| span.text == "let"));
    }
}


/// Infer a tree-sitter language from a file path (mirrors parsers-config.ts).
pub fn language_for_path(path: &str) -> &'static str {
    let extension = std::path::Path::new(path)
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("");
    match extension {
        "rs" => "rust",
        "js" | "mjs" | "cjs" => "javascript",
        "ts" => "typescript",
        "tsx" => "tsx",
        "json" | "jsonc" => "json",
        "sh" | "bash" => "bash",
        "py" => "python",
        "go" => "go",
        "java" => "java",
        "c" | "h" => "c",
        "cpp" | "cc" | "cxx" | "hpp" => "cpp",
        "css" => "css",
        "html" | "htm" => "html",
        "yaml" | "yml" => "yaml",
        "toml" => "toml",
        "lua" => "lua",
        "rb" => "ruby",
        "php" => "php",
        "md" | "markdown" => "markdown",
        _ => "text",
    }
}


/// Grammars linked into this build (H06).
pub fn linked_grammars() -> Vec<&'static str> {
    vec![
        "rust", "javascript", "typescript", "tsx", "json", "bash", "python", "go", "java",
        "c", "cpp", "css", "html", "yaml", "toml", "lua", "ruby", "php", "markdown",
    ]
}
