//! Port of `packages/cli/src/acp/content.ts` and `prompt.ts`.
//!
//! ACP prompts are structured content blocks; the core engine accepts text
//! plus file attachments. This module flattens the former into the latter and
//! converts stored message parts back into replay chunks.

use serde_json::{json, Value};

#[derive(Clone, Debug, PartialEq)]
pub enum PromptPart {
    Text {
        text: String,
        synthetic: bool,
        ignored: bool,
    },
    File {
        url: String,
        filename: String,
        mime: String,
    },
}

#[derive(Clone, Debug, Default)]
pub struct Prepared {
    pub text: String,
    pub files: Vec<Value>,
    pub synthetic: Vec<String>,
    pub invalid_image: bool,
}

/// `promptContentToParts` — text/audio annotations, images, resource links and
/// embedded resources. Unknown block types are ignored, as in TS.
pub fn prompt_parts(content: &[Value]) -> Vec<PromptPart> {
    content.iter().flat_map(block_to_parts).collect()
}

fn block_to_parts(block: &Value) -> Vec<PromptPart> {
    match block.get("type").and_then(Value::as_str) {
        Some("text") => {
            let text = block.get("text").and_then(Value::as_str).unwrap_or_default();
            let audience = block
                .get("annotations")
                .and_then(|a| a.get("audience"))
                .and_then(Value::as_array);
            let synthetic = audience.is_some_and(|values| {
                values.len() == 1 && values[0].as_str() == Some("assistant")
            });
            let ignored = audience.is_some_and(|values| {
                values.len() == 1 && values[0].as_str() == Some("user")
            });
            vec![PromptPart::Text {
                text: text.to_owned(),
                synthetic,
                ignored,
            }]
        }
        Some("image") => {
            let mime = block
                .get("mimeType")
                .and_then(Value::as_str)
                .unwrap_or("application/octet-stream")
                .to_owned();
            let data = block.get("data").and_then(Value::as_str);
            let uri = block.get("uri").and_then(Value::as_str);
            let (url, filename) = match data {
                Some(data) => (format!("data:{mime};base64,{data}"), filename_from_uri(uri).unwrap_or_else(|| "image".to_owned())),
                None => match uri {
                    Some(uri) if !uri.is_empty() => (uri.to_owned(), filename_from_uri(Some(uri)).unwrap_or_else(|| "image".to_owned())),
                    _ => return Vec::new(),
                },
            };
            vec![file_part(url, filename, mime)]
        }
        Some("resource_link") => vec![resource_link_part(block)],
        Some("resource") => resource_part(block),
        _ => Vec::new(),
    }
}

fn file_part(url: String, filename: String, mime: String) -> PromptPart {
    PromptPart::File { url, filename, mime }
}

fn resource_link_part(link: &Value) -> PromptPart {
    let uri = link.get("uri").and_then(Value::as_str).unwrap_or_default();
    let name = link.get("name").and_then(Value::as_str).unwrap_or_default();
    if let Some(path) = file_uri_path(uri) {
        return file_part(
            uri.to_owned(),
            if name.is_empty() {
                filename_from_str(&path).unwrap_or_else(|| "file".to_owned())
            } else {
                name.to_owned()
            },
            link.get("mimeType")
                .and_then(Value::as_str)
                .unwrap_or("text/plain")
                .to_owned(),
        );
    }
    if let Some(path) = zed_uri_path(uri) {
        return file_part(
            file_url(&path),
            if name.is_empty() {
                filename_from_str(&path).unwrap_or_else(|| "file".to_owned())
            } else {
                name.to_owned()
            },
            link.get("mimeType")
                .and_then(Value::as_str)
                .unwrap_or("text/plain")
                .to_owned(),
        );
    }
    let text = if name.is_empty() {
        uri.to_owned()
    } else {
        format!("[{name}]({uri})")
    };
    PromptPart::Text {
        text,
        synthetic: false,
        ignored: false,
    }
}

fn resource_part(block: &Value) -> Vec<PromptPart> {
    let Some(resource) = block.get("resource") else {
        return Vec::new();
    };
    let uri = resource.get("uri").and_then(Value::as_str).unwrap_or_default();
    if let Some(text) = resource.get("text").and_then(Value::as_str) {
        let (path, line) = file_uri_path(uri)
            .map(|path| {
                let line = uri
                    .split_once('#')
                    .and_then(|(_, fragment)| fragment.strip_prefix("L"))
                    .filter(|line| line.chars().all(|c| c.is_ascii_digit()))
                    .map(str::to_owned);
                (Some(path), line)
            })
            .unwrap_or((None, None));
        let label = match (path, line) {
            (Some(path), Some(line)) => format!("{path}:{line}"),
            (Some(path), None) => path,
            _ => uri.to_owned(),
        };
        return vec![PromptPart::Text {
            text: format!("[{label}]\n{text}"),
            synthetic: false,
            ignored: false,
        }];
    }
    let blob = resource.get("blob").and_then(Value::as_str).unwrap_or_default();
    let filename = filename_from_uri(Some(uri)).unwrap_or_else(|| "file".to_owned());
    let mime = resource
        .get("mimeType")
        .and_then(Value::as_str)
        .filter(|value| !value.is_empty())
        .map(str::to_owned)
        .unwrap_or_else(|| mime_from_name(&filename).to_owned());
    let url = if uri.starts_with("data:") {
        uri.to_owned()
    } else {
        format!("data:{mime};base64,{blob}")
    };
    vec![file_part(url, filename, mime)]
}

/// `ACPPrompt.prepare` — visible text is joined with newlines; synthetic
/// (assistant-audience) text is kept separately; unreadable image blocks are
/// rejected by the caller.
pub fn prepare(content: &[Value]) -> Prepared {
    let parts = prompt_parts(content);
    let mut prepared = Prepared::default();
    prepared.invalid_image = content.iter().any(|block| {
        block.get("type").and_then(Value::as_str) == Some("image")
            && block.get("data").and_then(Value::as_str).is_none()
            && block.get("uri").and_then(Value::as_str).is_none()
    });
    let mut texts = Vec::new();
    for part in parts {
        match part {
            PromptPart::Text {
                text,
                synthetic,
                ignored,
            } => {
                if synthetic {
                    prepared.synthetic.push(text);
                } else if !ignored {
                    texts.push(text);
                }
            }
            PromptPart::File { url, filename, mime } => {
                prepared.files.push(json!({
                    "uri": url,
                    "name": filename,
                    "mime": mime,
                }));
            }
        }
    }
    prepared.text = texts.join("\n");
    prepared
}

/// `partsToContentChunks` for replaying stored files on `session/load`.
pub fn file_content_chunks(files: &[Value]) -> Vec<Value> {
    files
        .iter()
        .filter_map(|file| {
            let source = file.get("source")?;
            let url = match source.get("type").and_then(Value::as_str) {
                Some("uri") => source.get("uri")?.as_str()?.to_owned(),
                _ => format!(
                    "data:{};base64,{}",
                    file.get("mime").and_then(Value::as_str).unwrap_or("application/octet-stream"),
                    source.get("data").and_then(Value::as_str).unwrap_or_default()
                ),
            };
            let name = file
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("file")
                .to_owned();
            let mime = file
                .get("mime")
                .and_then(Value::as_str)
                .unwrap_or("application/octet-stream")
                .to_owned();
            if mime.starts_with("image/") {
                let (mime, data) = data_url(&url)?;
                Some(json!({
                    "type": "image",
                    "mimeType": mime,
                    "data": data,
                    "uri": file_url(&name),
                }))
            } else if mime.starts_with("text/") || mime == "application/json" {
                let (mime, data) = data_url(&url)?;
                let text = decode_base64(data);
                Some(json!({
                    "type": "resource",
                    "resource": { "uri": file_url(&name), "mimeType": mime, "text": text },
                }))
            } else {
                let (mime, data) = data_url(&url)?;
                Some(json!({
                    "type": "resource",
                    "resource": { "uri": file_url(&name), "mimeType": mime, "blob": data },
                }))
            }
        })
        .collect()
}

fn data_url(url: &str) -> Option<(String, &str)> {
    let rest = url.strip_prefix("data:")?;
    let (mime, data) = rest.split_once(";base64,")?;
    Some((mime.to_owned(), data))
}

fn decode_base64(data: &str) -> String {
    // Small decoder for replayed text files; invalid input is skipped like TS.
    fn value(byte: u8) -> Option<u8> {
        match byte {
            b'A'..=b'Z' => Some(byte - b'A'),
            b'a'..=b'z' => Some(byte - b'a' + 26),
            b'0'..=b'9' => Some(byte - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }
    let bytes = data.as_bytes();
    let mut output = Vec::with_capacity(bytes.len() * 3 / 4);
    let mut chunk = 0u32;
    let mut bits = 0u32;
    for &byte in bytes {
        if byte == b'=' || byte.is_ascii_whitespace() {
            continue;
        }
        let Some(digit) = value(byte) else { return String::new() };
        chunk = (chunk << 6) | digit as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            output.push((chunk >> bits) as u8);
        }
    }
    String::from_utf8_lossy(&output).into_owned()
}

pub fn file_url(path: &str) -> String {
    let path = path.replace('\\', "/");
    let path = path.trim_start_matches('/');
    format!("file:///{path}")
}

fn file_uri_path(uri: &str) -> Option<String> {
    let rest = uri.strip_prefix("file:")?;
    let rest = rest.trim_start_matches("//");
    let path = rest.split(['?', '#']).next()?;
    if path.is_empty() {
        None
    } else {
        Some(percent_decode(path))
    }
}

fn zed_uri_path(uri: &str) -> Option<String> {
    if !uri.starts_with("zed:") {
        return None;
    }
    let query = uri.split_once('?')?.1;
    query
        .split('&')
        .find_map(|pair| pair.strip_prefix("path="))
        .map(percent_decode)
}

fn filename_from_uri(uri: Option<&str>) -> Option<String> {
    let uri = uri?;
    if uri.starts_with("data:") {
        return None;
    }
    if let Some(path) = zed_uri_path(uri) {
        return filename_from_str(&path);
    }
    if let Some(path) = file_uri_path(uri) {
        return filename_from_str(&path);
    }
    filename_from_str(uri.split(['?', '#']).next().unwrap_or(uri))
}

fn filename_from_str(path: &str) -> Option<String> {
    let trimmed = path.trim_end_matches('/');
    let name = trimmed.rsplit('/').next().unwrap_or(trimmed);
    let name = percent_decode(name);
    if name.is_empty() { None } else { Some(name) }
}

fn mime_from_name(name: &str) -> &'static str {
    match name.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase()).as_deref() {
        Some("png") => "image/png",
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("svg") => "image/svg+xml",
        Some("json") => "application/json",
        Some("txt") | Some("md") | Some("rs") | Some("ts") | Some("js") => "text/plain",
        _ => "application/octet-stream",
    }
}

fn percent_decode(value: &str) -> String {
    let bytes = value.as_bytes();
    let mut output = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = &value[index + 1..index + 3];
            if let Ok(byte) = u8::from_str_radix(hex, 16) {
                output.push(byte);
                index += 3;
                continue;
            }
        }
        output.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&output).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flattens_content_blocks() {
        let parts = prompt_parts(&[
            json!({ "type": "text", "text": "look" }),
            json!({ "type": "text", "text": "hint", "annotations": { "audience": ["assistant"] } }),
            json!({ "type": "text", "text": "ignore", "annotations": { "audience": ["user"] } }),
            json!({ "type": "image", "mimeType": "image/png", "data": "AA==", "uri": "file:///tmp/a.png" }),
            json!({ "type": "resource_link", "uri": "file:///tmp/notes.txt", "name": "notes" }),
            json!({ "type": "resource", "resource": { "uri": "https://example.com/a", "mimeType": "text/plain", "text": "body" } }),
        ]);
        assert_eq!(parts.len(), 6);
        assert_eq!(parts[0], PromptPart::Text { text: "look".into(), synthetic: false, ignored: false });
        assert!(matches!(parts[1], PromptPart::Text { synthetic: true, .. }));
        assert!(matches!(parts[2], PromptPart::Text { ignored: true, .. }));
        assert!(matches!(&parts[3], PromptPart::File { mime, .. } if mime == "image/png"));
        assert!(matches!(&parts[4], PromptPart::File { filename, .. } if filename == "notes"));

        let prepared = prepare(&[json!({ "type": "text", "text": "hello" }), json!({ "type": "text", "text": "hint", "annotations": { "audience": ["assistant"] } })]);
        assert_eq!(prepared.text, "hello");
        assert_eq!(prepared.synthetic, vec!["hint"]);
    }

    #[test]
    fn rejects_empty_image() {
        assert!(prepare(&[json!({ "type": "image", "mimeType": "image/png" })]).invalid_image);
    }
}
