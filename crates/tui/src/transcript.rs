//! Transcript rendering shared by streaming rows and session switching.
//!
//! Mirrors `routes/session/message-parts.tsx`: user prompts, assistant text,
//! reasoning blocks and tool calls with their input/result are all visible.

use opencode_core::session::schema::{Message, Part, ToolState};

fn compact(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(text) => text.clone(),
        other => serde_json::to_string(other).unwrap_or_default(),
    }
}

/// Turn a stored message list into plain transcript rows.
pub fn rows(messages: &[Message]) -> Vec<String> {
    let mut out = Vec::new();
    for message in messages {
        match message {
            Message::User { text, .. } => {
                for line in text.lines() {
                    out.push(format!("> {line}"));
                }
            }
            Message::Assistant { parts, .. } => {
                for part in parts {
                    match part {
                        Part::Text { text, .. } => {
                            for line in text.lines() {
                                out.push(line.to_owned());
                            }
                        }
                        Part::Reasoning { text, .. } => {
                            let first = text.lines().next().unwrap_or("").chars().take(72).collect::<String>();
                            out.push(format!("◌ thinking: {first}"));
                            for line in text.lines().skip(1).take(8) {
                                out.push(format!("  {line}"));
                            }
                        }
                        Part::Tool { tool, state, .. } => out.extend(tool_rows(tool, state)),
                    }
                }
            }
            Message::Idle { .. } => {}
        }
    }
    out
}

/// Rows for a single tool part (also used for live streaming updates).
pub fn tool_rows(tool: &str, state: &ToolState) -> Vec<String> {
    let (status, input, output) = match state {
        ToolState::Pending { input } => ("⋯", input, None),
        ToolState::Running { input, .. } => ("●", input, None),
        ToolState::Completed { input, content, .. } => {
            ("✔", input, content.first().map(|entry| entry.text.clone()))
        }
        ToolState::Error { input, error, .. } => ("✖", input, Some(error.message.clone())),
    };
    let detail = compact(input);
    let detail = detail.chars().take(160).collect::<String>();
    let mut row = format!("{status} {tool}");
    if !detail.is_empty() {
        row.push_str(&format!("  {detail}"));
    }
    let mut result = vec![row];
    if let Some(output) = output {
        for line in output.lines().take(8) {
            result.push(format!("    {line}"));
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::rows;
    use opencode_core::session::schema::Message;

    #[test]
    fn renders_all_part_kinds() {
        let messages: Vec<Message> = serde_json::from_str(
            r#"[
              {"type":"user","id":"msg_u","sessionID":"ses_test","text":"hello","time":{"created":0}},
              {"type":"assistant","id":"msg_a","sessionID":"ses_test","time":{"created":0},
               "agent":"build","model":{"providerID":"mock","id":"mock"},
               "content":[
                 {"type":"reasoning","text":"planning"},
                 {"type":"tool","id":"call_1","name":"read","state":{"status":"completed","input":{"path":"a.rs"},"content":[],"metadata":null}},
                 {"type":"text","text":"answer"}
               ]}
            ]"#,
        )
        .unwrap();
        let rendered = rows(&messages);
        assert!(rendered.iter().any(|line| line == "> hello"));
        assert!(rendered.iter().any(|line| line.contains("thinking")));
        assert!(rendered.iter().any(|line| line.contains("✔ read")));
        assert!(rendered.iter().any(|line| line == "answer"));
    }
}
