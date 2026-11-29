//! Provider semantics shared by all adapters: error classification, backoff,
//! tool-call accumulation, usage/cost and prompt-cache keys.

use crate::model;
use serde_json::Value;
use std::collections::BTreeMap;
use std::hash::{Hash, Hasher};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ErrorKind {
    Authentication,
    RateLimit,
    InvalidRequest,
    Server,
    Transient,
}

/// Classify an HTTP status (and optional body) the way the TS providers do.
pub fn classify_error(status: u16, body: &str) -> ErrorKind {
    match status {
        401 | 403 => ErrorKind::Authentication,
        429 => ErrorKind::RateLimit,
        400 | 404 | 422 => ErrorKind::InvalidRequest,
        500..=599 => ErrorKind::Server,
        _ => {
            let lower = body.to_ascii_lowercase();
            if lower.contains("timeout") || lower.contains("connection") || lower.contains("eof") {
                ErrorKind::Transient
            } else {
                ErrorKind::Server
            }
        }
    }
}

pub fn retryable(kind: ErrorKind) -> bool {
    matches!(kind, ErrorKind::RateLimit | ErrorKind::Server | ErrorKind::Transient)
}

/// Exponential backoff capped at 8 seconds, with Retry-After seconds when present.
pub fn backoff(attempt: usize, retry_after: Option<u64>) -> std::time::Duration {
    let seconds = retry_after.unwrap_or_else(|| 1u64 << attempt.min(3));
    std::time::Duration::from_secs(seconds.min(8))
}

/// Merge streaming tool-call argument fragments by call id.
#[derive(Clone, Debug, Default)]
pub struct ToolCallAccumulator {
    calls: BTreeMap<String, (String, String)>,
}

impl ToolCallAccumulator {
    pub fn push(&mut self, id: &str, name: &str, fragment: &str) {
        let entry = self.calls.entry(id.to_owned()).or_insert_with(|| (name.to_owned(), String::new()));
        if entry.0.is_empty() {
            entry.0 = name.to_owned();
        }
        entry.1.push_str(fragment);
    }

    pub fn finish(&self) -> Vec<(String, String, Value)> {
        self.calls
            .iter()
            .map(|(id, (name, arguments))| {
                let parsed = serde_json::from_str(arguments).unwrap_or(Value::Null);
                (id.clone(), name.clone(), parsed)
            })
            .collect()
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Usage {
    pub input: u64,
    pub output: u64,
    pub cache_read: u64,
}

impl Usage {
    pub fn add(&mut self, input: u64, output: u64) {
        self.input += input;
        self.output += output;
    }

    /// Cost in USD using the model catalog pricing (per million tokens).
    pub fn cost(&self, provider: &str, model: &str) -> f64 {
        let info = model::find(provider, model);
        match info {
            Some(info) => {
                (self.input as f64 * info.input_cost + self.output as f64 * info.output_cost) / 1_000_000.0
            }
            None => 0.0,
        }
    }
}

/// Stable prompt-cache key over provider, model, system prompt and messages.
pub fn cache_key(provider: &str, request: &crate::model::Request) -> String {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_string(&(provider, &request.model, &request.system, &request.messages))
        .unwrap_or_default()
        .hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Request;

    #[test]
    fn classifies_provider_errors() {
        assert_eq!(classify_error(401, ""), ErrorKind::Authentication);
        assert_eq!(classify_error(429, ""), ErrorKind::RateLimit);
        assert_eq!(classify_error(400, ""), ErrorKind::InvalidRequest);
        assert_eq!(classify_error(503, ""), ErrorKind::Server);
        assert_eq!(classify_error(0, "connection reset"), ErrorKind::Transient);
        assert!(retryable(ErrorKind::RateLimit));
        assert!(!retryable(ErrorKind::Authentication));
        assert_eq!(backoff(3, Some(2)), std::time::Duration::from_secs(2));
        assert_eq!(backoff(1, None), std::time::Duration::from_secs(2));
    }

    #[test]
    fn merges_streamed_tool_arguments() {
        let mut accumulator = ToolCallAccumulator::default();
        accumulator.push("call_1", "shell", "{\"com");
        accumulator.push("call_1", "shell", "mand\":\"ls\"}");
        let calls = accumulator.finish();
        assert_eq!(calls[0].0, "call_1");
        assert_eq!(calls[0].2["command"], "ls");
    }

    #[test]
    fn computes_cost_and_cache_keys() {
        let mut usage = Usage::default();
        usage.add(1_000_000, 1_000_000);
        let cost = usage.cost("anthropic", "claude-sonnet-4-5");
        assert!((cost - 18.0).abs() < 0.001);
        assert_eq!(usage.cost("unknown", "unknown"), 0.0);

        let request = Request {
            model: "mock".to_owned(),
            system: "s".to_owned(),
            messages: Vec::new(),
            tools: Vec::new(),
            max_tokens: 10,
        ..Default::default()
        };
        assert_eq!(cache_key("mock", &request), cache_key("mock", &request));
    }
}
