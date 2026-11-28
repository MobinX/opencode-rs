//! Port of the JSONC stripping the TS client uses for `opencode.json`.

/// Remove `//` and `/* ... */` comments while leaving string contents untouched.
pub fn strip_comments(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(input.len());
    let mut i = 0;
    let mut in_string = false;
    let mut escaped = false;
    while i < bytes.len() {
        let b = bytes[i];
        if in_string {
            out.push(b as char);
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        match b {
            b'"' => {
                in_string = true;
                out.push('"');
                i += 1;
            }
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'/' => {
                while i < bytes.len() && bytes[i] != b'\n' {
                    i += 1;
                }
            }
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'*' => {
                i += 2;
                while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                    if bytes[i] == b'\n' {
                        out.push('\n');
                    }
                    i += 1;
                }
                i = (i + 2).min(bytes.len());
            }
            _ => {
                out.push(b as char);
                i += 1;
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::strip_comments;

    #[test]
    fn strips_comments_but_keeps_strings() {
        let src = "{\n// comment\n\"url\": \"http://x\", /* block */ \"a\": 1\n}";
        let out = strip_comments(src);
        let value: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(value["url"], "http://x");
        assert_eq!(value["a"], 1);
    }
}


#[cfg(test)]
mod edge_tests {
    use super::strip_comments;

    #[test]
    fn keeps_comment_markers_inside_strings() {
        let src = r#"{"url":"http://x/*not*/","text":"a // b"}"#;
        let out = strip_comments(src);
        let value: serde_json::Value = serde_json::from_str(&out).unwrap();
        assert_eq!(value["url"], "http://x/*not*/");
        assert_eq!(value["text"], "a // b");
    }

    #[test]
    fn handles_unterminated_comments() {
        let out = strip_comments("{\"a\":1} /* unterminated");
        assert!(serde_json::from_str::<serde_json::Value>(&out).is_ok());
    }
}
