//! TS server HTTP conventions: `{ "data": ... }` envelopes on reads,
//! `204` with an empty body on mutations, error payloads on failures.

use serde_json::{json, Value};

#[derive(Debug, Clone)]
pub struct ApiReply {
    pub status: u16,
    pub body: Option<Value>,
}

pub fn data(value: Value) -> ApiReply {
    ApiReply {
        status: 200,
        body: Some(json!({ "data": value })),
    }
}

/// A paginated read: `{ data: [...], cursor: { previous, next } }` with TS
/// base64(JSON) cursor strings anchoring the first/last returned item.
pub fn page(value: Value) -> ApiReply {
    page_cursors(value, None)
}

pub fn page_cursors(value: Value, cursor: Option<&str>) -> ApiReply {
    let (mut previous, mut next) = (Value::Null, Value::Null);
    if let Some(items) = value.as_array() {
        if !items.is_empty() {
            let anchor = |id: &str, direction: &str| {
                let payload = json!({ "id": id, "order": "desc", "direction": direction });
                Value::String(base64_encode(payload.to_string().as_bytes()))
            };
            if let Some(first) = items[0].get("id").and_then(Value::as_str) {
                previous = anchor(first, "previous");
            }
            if let Some(last) = items[items.len() - 1].get("id").and_then(Value::as_str) {
                next = anchor(last, "next");
            }
        }
    }
    // Honor an incoming cursor: slice relative to its anchor id.
    let mut value = value;
    if let Some(cursor) = cursor.and_then(|raw| decode_cursor(raw)) {
        if let Some(items) = value.as_array().cloned() {
            let position = items.iter().position(|item| {
                item.get("id").and_then(Value::as_str) == Some(cursor.id.as_str())
            });
            let sliced = match position {
                Some(index) if cursor.direction == "previous" => items[index..].to_vec(),
                Some(index) => items[..index].to_vec(),
                None => items,
            };
            value = Value::Array(sliced);
        }
    }
    ApiReply {
        status: 200,
        body: Some(json!({ "data": value, "cursor": { "previous": previous, "next": next } })),
    }
}

struct Cursor {
    id: String,
    direction: String,
}

fn decode_cursor(raw: &str) -> Option<Cursor> {
    let bytes = base64_decode(raw)?;
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    Some(Cursor {
        id: value.get("id")?.as_str()?.to_owned(),
        direction: value
            .get("direction")
            .and_then(Value::as_str)
            .unwrap_or("next")
            .to_owned(),
    })
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn base64_encode(input: &[u8]) -> String {
    let mut out = String::new();
    for chunk in input.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { B64[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { B64[n as usize & 63] as char } else { '=' });
    }
    out
}

pub fn base64_decode(input: &str) -> Option<Vec<u8>> {
    let mut table = [255u8; 256];
    for (index, byte) in B64.iter().enumerate() {
        table[*byte as usize] = index as u8;
    }
    let mut out = Vec::new();
    let mut buffer = 0u32;
    let mut bits = 0u32;
    for byte in input.bytes() {
        if byte == b'=' || byte == b'\n' || byte == b'\r' {
            continue;
        }
        let value = table[byte as usize];
        if value == 255 {
            return None;
        }
        buffer = (buffer << 6) | value as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((buffer >> bits) as u8);
        }
    }
    Some(out)
}

/// A read whose payload is already the exact response body (e.g. `/api/info`).
pub fn raw(value: Value) -> ApiReply {
    ApiReply {
        status: 200,
        body: Some(value),
    }
}

/// `204 No Content` — every mutation in the TS server.
pub fn empty() -> ApiReply {
    ApiReply {
        status: 204,
        body: None,
    }
}

pub fn not_found(message: &str) -> ApiReply {
    error(404, message)
}

pub fn bad_request(message: &str) -> ApiReply {
    error(400, message)
}

pub fn error(status: u16, message: &str) -> ApiReply {
    ApiReply {
        status,
        body: Some(json!({ "error": message })),
    }
}
