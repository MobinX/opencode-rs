//! Robustness checks for TS-compatible query serialization.

use opencode_protocol::query::{encode_form, encode_uri_component, search};
use serde_json::{json, Value};

fn next(seed: &mut u64) -> u64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    *seed
}

#[test]
fn serializers_are_total() {
    let alphabet = "abc XYZ/&?=+%~*_'()!ü✓";
    let chars: Vec<char> = alphabet.chars().collect();
    let mut seed = 0xfeed_face_cafe_beefu64;
    for _ in 0..1000 {
        let len = (next(&mut seed) % 40) as usize;
        let value: String = (0..len)
            .map(|_| chars[(next(&mut seed) as usize) % chars.len()])
            .collect();
        assert!(!encode_form(&value).contains('\n'));
        assert!(!encode_uri_component(&value).contains(' '));
        let nested = json!({ "key": value, "list": [1, null, true], "empty": {} });
        let output = search("location", &nested);
        assert!(output.is_ascii());
        let _ = serde_json::from_str::<Value>(&serde_json::to_string(&nested).unwrap()).unwrap();
    }
}
