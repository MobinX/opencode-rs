//! TS server HTTP conventions: `{ "data": ... }` envelopes on reads,
//! `204` with an empty body on mutations, and tagged error envelopes on failures.
//!
//! The TS server uses Effect's `Schema.TaggedError`: failures are the flat error
//! object itself (`{ "_tag": "SessionNotFoundError", sessionID, message }`),
//! never `{ "error": ... }`. Each error class carries its own `httpApiStatus`.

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

/// `Location.response(...)` wraps data together with the resolved location.
pub fn location_data(directory: &str, value: Value) -> ApiReply {
    ApiReply {
        status: 200,
        body: Some(json!({
            "location": { "directory": directory },
            "data": value,
        })),
    }
}

/// A paginated read: `{ data: [...], cursor: { previous, next } }` with TS
/// base64url(JSON) cursor strings anchoring the first/last returned item.
pub fn page(value: Value) -> ApiReply {
    page_cursors(value, None)
}

pub fn page_cursors(value: Value, cursor: Option<&str>) -> ApiReply {
    page_cursors_with(value, cursor, "desc")
}

/// A page honoring a message-style cursor (base64url `{id,order,direction}`).
pub fn page_cursors_with(value: Value, cursor: Option<&str>, order: &str) -> ApiReply {
    let value = slice_at_cursor(value, cursor);
    page_cursors_filtered(value, order, &json!({}))
}

/// Build a page response with cursors that carry the originating filters, as
/// TS `ListCursor` does. Callers do their own slicing and pass the already
/// ordered page here.
pub fn page_cursors_filtered(value: Value, order: &str, filters: &Value) -> ApiReply {
    let (mut previous, mut next) = (Value::Null, Value::Null);
    if let Some(items) = value.as_array() {
        if !items.is_empty() {
            let anchor = |item: &Value, direction: &str| {
                let mut payload = filters.clone();
                if !payload.is_object() {
                    payload = json!({});
                }
                payload["id"] = json!(item.get("id").and_then(Value::as_str).unwrap_or_default());
                if let Some(time) = item.get("time").and_then(|time| time.get("updated").or_else(|| time.get("created"))) {
                    payload["time"] = time.clone();
                }
                payload["order"] = json!(order);
                payload["direction"] = json!(direction);
                Value::String(base64url_encode(payload.to_string().as_bytes()))
            };
            if let Some(first) = items.first() {
                previous = anchor(first, "previous");
            }
            if let Some(last) = items.last() {
                next = anchor(last, "next");
            }
        }
    }
    ApiReply {
        status: 200,
        body: Some(json!({ "data": value, "cursor": { "previous": previous, "next": next } })),
    }
}

/// Slice a page relative to a cursor anchor (used by the message handler).
pub fn slice_at_cursor(value: Value, cursor: Option<&str>) -> Value {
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
    value
}

#[derive(Debug, Clone)]
pub struct Cursor {
    pub id: String,
    pub time: Option<i64>,
    pub order: Option<String>,
    pub direction: String,
}

pub fn decode_cursor(raw: &str) -> Option<Cursor> {
    let bytes = base64url_decode(raw)?;
    let value: Value = serde_json::from_slice(&bytes).ok()?;
    Some(Cursor {
        id: value.get("id")?.as_str()?.to_owned(),
        time: value.get("time").and_then(Value::as_i64),
        order: value.get("order").and_then(Value::as_str).map(str::to_owned),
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

/// `Buffer.toString("base64url")` — standard base64 with `+/` mapped to `-_`
/// and padding dropped.
pub fn base64url_encode(input: &[u8]) -> String {
    base64_encode(input)
        .trim_end_matches('=')
        .replace('+', "-")
        .replace('/', "_")
}

pub fn base64_decode(input: &str) -> Option<Vec<u8>> {
    decode_b64_table(input, B64)
}

pub fn base64url_decode(input: &str) -> Option<Vec<u8>> {
    const URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    decode_b64_table(input, URL)
}

fn decode_b64_table(input: &str, table: &[u8; 64]) -> Option<Vec<u8>> {
    let mut lookup = [255u8; 256];
    for (index, byte) in table.iter().enumerate() {
        lookup[*byte as usize] = index as u8;
    }
    let mut out = Vec::new();
    let mut buffer = 0u32;
    let mut bits = 0u32;
    for byte in input.bytes() {
        if byte == b'=' || byte == b'\n' || byte == b'\r' {
            continue;
        }
        let value = lookup[byte as usize];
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

/// Flat typed error object (`_tag` + the error's fields).
pub fn tagged(status: u16, tag: &str, fields: Value) -> ApiReply {
    let mut body = json!({ "_tag": tag });
    if let Value::Object(entries) = fields {
        for (key, value) in entries {
            body[key] = value;
        }
    }
    ApiReply {
        status,
        body: Some(body),
    }
}

pub fn error(status: u16, message: &str) -> ApiReply {
    tagged(status, "UnknownError", json!({ "message": message, "ref": Value::Null }))
}

pub fn invalid_request(message: &str) -> ApiReply {
    tagged(400, "InvalidRequestError", json!({ "message": message }))
}

pub fn invalid_request_field(message: &str, field: &str) -> ApiReply {
    tagged(400, "InvalidRequestError", json!({ "message": message, "field": field }))
}

pub fn invalid_cursor(message: &str) -> ApiReply {
    tagged(400, "InvalidCursorError", json!({ "message": message }))
}

pub fn unauthorized(message: &str) -> ApiReply {
    tagged(401, "UnauthorizedError", json!({ "message": message }))
}

pub fn conflict(message: &str, resource: &str) -> ApiReply {
    tagged(409, "ConflictError", json!({ "message": message, "resource": resource }))
}

pub fn session_busy(session_id: &str) -> ApiReply {
    tagged(
        409,
        "SessionBusyError",
        json!({
            "sessionID": session_id,
            "message": format!("Session is busy: {session_id}"),
        }),
    )
}

pub fn service_unavailable(message: &str, service: &str) -> ApiReply {
    tagged(
        503,
        "ServiceUnavailableError",
        json!({ "message": message, "service": service }),
    )
}

pub fn not_found(tag: &str, fields: Value) -> ApiReply {
    tagged(404, tag, fields)
}

pub fn session_not_found(session_id: &str) -> ApiReply {
    not_found(
        "SessionNotFoundError",
        json!({
            "sessionID": session_id,
            "message": format!("Session not found: {session_id}"),
        }),
    )
}

pub fn message_not_found(session_id: &str, message_id: &str) -> ApiReply {
    not_found(
        "MessageNotFoundError",
        json!({
            "sessionID": session_id,
            "messageID": message_id,
            "message": format!("Message not found: {message_id}"),
        }),
    )
}

pub fn permission_not_found(request_id: &str) -> ApiReply {
    not_found(
        "PermissionNotFoundError",
        json!({
            "requestID": request_id,
            "message": format!("Permission request not found: {request_id}"),
        }),
    )
}

pub fn form_not_found(id: &str) -> ApiReply {
    not_found("FormNotFoundError", json!({ "id": id, "message": format!("Form not found: {id}") }))
}

pub fn worktree_error(message: &str, force_required: Option<bool>) -> ApiReply {
    let mut data = json!({ "message": message });
    if let Some(force) = force_required {
        data["forceRequired"] = json!(force);
    }
    tagged(400, "WorktreeError", json!({ "name": "WorktreeError", "data": data }))
}
