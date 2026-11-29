//! Port of `packages/cli/src/acp/tool.ts` — ACP tool call content blocks.

use serde_json::{json, Value};
use std::path::{Component, Path, PathBuf};

pub fn canonical_name(tool: &str) -> &str {
    match tool.to_ascii_lowercase().as_str() {
        "bash" => "shell",
        "task" => "subagent",
        "apply_patch" => "patch",
        _ => tool,
    }
}

pub fn to_kind(tool: &str) -> &'static str {
    match canonical_name(tool) {
        "shell" => "execute",
        "webfetch" => "fetch",
        "edit" | "patch" | "write" => "edit",
        "grep" | "glob" | "context" | "context7_resolve_library_id" | "context7_get_library_docs" => "search",
        "read" => "read",
        "subagent" => "think",
        _ => "other",
    }
}

pub fn string_value(value: Option<&Value>) -> Option<&str> {
    value.and_then(Value::as_str).filter(|text| !text.is_empty())
}

pub fn file_path(input: &Value) -> Option<&str> {
    string_value(input.get("path")).or_else(|| string_value(input.get("filePath")))
}

fn absolute(path: &str, cwd: &str) -> String {
    let path = Path::new(path);
    let joined: PathBuf = if path.is_absolute() {
        path.to_path_buf()
    } else {
        Path::new(cwd).join(path)
    };
    let mut normalized = PathBuf::new();
    for component in joined.components() {
        match component {
            Component::ParentDir => {
                normalized.pop();
            }
            Component::CurDir => {}
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized.to_string_lossy().into_owned()
}

pub fn to_locations(tool: &str, input: &Value, cwd: &str) -> Vec<Value> {
    let values: Vec<Option<&str>> = match canonical_name(tool) {
        "shell" => vec![input
            .get("workdir")
            .and_then(Value::as_str)
            .or_else(|| input.get("cwd").and_then(Value::as_str))
            .or(Some(cwd))],
        "read" | "edit" | "write" => vec![file_path(input)],
        "grep" | "glob" | "context" | "context7_resolve_library_id" | "context7_get_library_docs" => {
            vec![string_value(input.get("path"))]
        }
        "external_directory" => vec![string_value(input.get("filepath"))],
        _ => Vec::new(),
    };
    let mut seen = Vec::new();
    for value in values.into_iter().flatten() {
        let path = absolute(value, cwd);
        if !seen.contains(&path) {
            seen.push(path);
        }
    }
    seen.into_iter().map(|path| json!({ "path": path })).collect()
}

fn title(tool: &str, input: &Value, fallback: Option<&str>) -> String {
    if canonical_name(tool) == "shell" {
        string_value(input.get("command"))
            .or_else(|| string_value(input.get("cmd")))
            .or(fallback)
            .unwrap_or(tool)
            .to_owned()
    } else {
        fallback.unwrap_or(tool).to_owned()
    }
}

fn raw_input(tool: &str, input: &Value, cwd: &str) -> Value {
    if canonical_name(tool) == "shell" && input.get("cwd").is_none() && input.get("workdir").is_none() {
        let mut input = input.clone();
        if let Some(object) = input.as_object_mut() {
            object.insert("cwd".to_owned(), json!(cwd));
        }
        input
    } else {
        input.clone()
    }
}

pub fn pending_tool_call(tool: &str, id: &str, input: &Value, fallback_title: Option<&str>, cwd: &str) -> Value {
    json!({
        "toolCallId": id,
        "name": tool,
        "title": title(tool, input, fallback_title),
        "kind": to_kind(tool),
        "status": "pending",
        "locations": to_locations(tool, input, cwd),
        "rawInput": raw_input(tool, input, cwd),
    })
}

pub fn running_tool_update(tool: &str, id: &str, input: &Value, cwd: &str) -> Value {
    json!({
        "toolCallId": id,
        "status": "in_progress",
        "kind": to_kind(tool),
        "title": title(tool, input, None),
        "locations": to_locations(tool, input, cwd),
        "rawInput": raw_input(tool, input, cwd),
    })
}

fn tool_content(content: &[Value]) -> Vec<Value> {
    content
        .iter()
        .filter_map(|part| {
            let kind = part.get("type").and_then(Value::as_str)?;
            if kind == "text" {
                return Some(json!({
                    "type": "content",
                    "content": { "type": "text", "text": part.get("text").and_then(Value::as_str).unwrap_or_default() },
                }));
            }
            if kind == "image" {
                let uri = part.get("uri").and_then(Value::as_str)?;
                let rest = uri.strip_prefix("data:")?;
                let (mime, data) = rest.split_once(";base64,")?;
                if !mime.starts_with("image/") {
                    return None;
                }
                return Some(json!({
                    "type": "content",
                    "content": { "type": "image", "mimeType": mime, "data": data },
                }));
            }
            None
        })
        .collect()
}

pub fn completed_tool_update(
    tool: &str,
    id: &str,
    input: &Value,
    content: &[Value],
    metadata: Option<&Value>,
    cwd: &str,
) -> Value {
    json!({
        "toolCallId": id,
        "status": "completed",
        "locations": to_locations(tool, input, cwd),
        "content": tool_content(content),
        "rawOutput": {
            "metadata": metadata.cloned().unwrap_or(Value::Null),
        },
    })
}

pub fn error_tool_update(
    tool: &str,
    id: &str,
    input: &Value,
    content: &[Value],
    metadata: Option<&Value>,
    error: &str,
    cwd: &str,
) -> Value {
    let mut content = tool_content(content);
    content.push(json!({ "type": "content", "content": { "type": "text", "text": error } }));
    json!({
        "toolCallId": id,
        "status": "failed",
        "kind": to_kind(tool),
        "title": title(tool, input, None),
        "locations": to_locations(tool, input, cwd),
        "rawInput": raw_input(tool, input, cwd),
        "content": content,
        "rawOutput": {
            "metadata": metadata.cloned().unwrap_or(Value::Null),
            "error": error,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_kinds_and_locations() {
        assert_eq!(to_kind("bash"), "execute");
        assert_eq!(to_kind("apply_patch"), "edit");
        let input = json!({ "command": "ls", "path": "notes.txt" });
        let call = pending_tool_call("shell", "call_1", &input, None, "/project");
        assert_eq!(call["status"], "pending");
        assert_eq!(call["title"], "ls");
        assert_eq!(call["kind"], "execute");
        assert_eq!(call["locations"][0]["path"], "/project");
        assert_eq!(call["rawInput"]["cwd"], "/project");
        let update = completed_tool_update("read", "call_2", &input, &[json!({"type":"text","text":"ok"})], None, "/project");
        assert_eq!(update["status"], "completed");
        assert_eq!(update["content"][0]["content"]["text"], "ok");
        assert_eq!(update["locations"][0]["path"], "/project/notes.txt");
    }
}
