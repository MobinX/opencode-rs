//! Port of the TypeScript client's URL/query serialization (`URLSearchParams` semantics).
//! Verified byte-for-byte against `parity/ts-requests.json` recorded from TypeScript.

use serde_json::Value;

fn is_safe(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'*')
}

/// `encodeURIComponent` — used for path segments (spaces become `%20`).
pub fn encode_uri_component(value: &str) -> String {
    let mut out = String::new();
    for byte in value.as_bytes() {
        if is_safe(*byte) || matches!(byte, b'!' | b'~' | b'\'' | b'(' | b')') {
            out.push(*byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Path encoder used by the TS client: keeps `/` but escapes `#`, `?`, spaces, etc.
pub fn encode_uri(value: &str) -> String {
    let mut out = String::new();
    for byte in value.as_bytes() {
        if is_safe(*byte) || matches!(byte, b'!' | b'~' | b'\'' | b'(' | b')' | b'/') {
            out.push(*byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Form-urlencoded — used for query values (spaces become `+`, `~` becomes `%7E`).
pub fn encode_form(value: &str) -> String {
    let mut out = String::new();
    for byte in value.as_bytes() {
        if is_safe(*byte) {
            out.push(*byte as char);
        } else if *byte == b' ' {
            out.push('+');
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// JavaScript's `String(number)` for the values the generated client accepts.
pub fn js_number(value: f64) -> String {
    if value == 0.0 {
        return "0".to_owned();
    }
    let absolute = value.abs();
    if absolute >= 1e21 || absolute < 1e-6 {
        let mut text = format!("{value:e}");
        let (mantissa, exponent) = text.split_once('e').unwrap();
        let exponent: i32 = exponent.parse().unwrap_or(0);
        text = format!("{}e{}{}", mantissa.trim_end_matches('0').trim_end_matches('.'), if exponent >= 0 { "+" } else { "" }, exponent);
        text
    } else {
        let mut text = value.to_string();
        if text.ends_with(".0") {
            text.truncate(text.len() - 2);
        }
        text
    }
}

fn scalar(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) => number
            .as_f64()
            .map(js_number)
            .unwrap_or_else(|| number.to_string()),
        Value::String(text) => text.clone(),
        _ => String::new(),
    }
}

fn push(pairs: &mut Vec<(String, String)>, key: &str, value: &Value) {
    match value {
        Value::Array(items) => {
            for item in items {
                push(pairs, key, item);
            }
        }
        Value::Object(entries) => {
            for (name, child) in entries {
                push(pairs, &format!("{key}[{name}]"), child);
            }
        }
        _ => pairs.push((encode_form(key), encode_form(&scalar(value)))),
    }
}

/// Build a `URLSearchParams`-compatible query string for `location[value]`.
pub fn search(key: &str, value: &Value) -> String {
    let mut pairs = Vec::new();
    push(&mut pairs, key, value);
    pairs
        .into_iter()
        .map(|(key, value)| format!("{key}={value}"))
        .collect::<Vec<_>>()
        .join("&")
}
