//! JSON decode errors name a position, not a field path (A01).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    pub line: usize,
    pub column: usize,
}

/// Decode with a positioned error instead of a field path.
pub fn decode<T: serde::de::DeserializeOwned>(text: &str) -> Result<T, Position> {
    serde_json::from_str(text).map_err(|error| Position {
        line: error.line(),
        column: error.column(),
    })
}

#[cfg(test)]
mod tests {
    use super::{decode, Position};
    use serde_json::Value;

    #[test]
    fn reports_position() {
        assert!(decode::<Value>(r#"{"a":1}"#).is_ok());
        assert_eq!(decode::<Value>("{\n  bad}").err().unwrap(), Position { line: 2, column: 3 });
    }
}
