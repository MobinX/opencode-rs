//! Prompt history, stash and frecency (`packages/tui/src/prompt/history.ts`).
//!
//! TS stores one JSON object per line at `state/prompt-history.jsonl` with the
//! `PromptInfo` shape (`text`, `files`, `agents`, `skills`, `pasted`, `mode`).
//! We keep the same on-disk format so histories survive a TS <-> Rust switch.

use opencode_util::paths;
use serde::{Deserialize, Serialize};

pub const MAX_HISTORY_ENTRIES: usize = 50;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptEntry {
    pub text: String,
    #[serde(default)]
    pub files: Vec<serde_json::Value>,
    #[serde(default)]
    pub agents: Vec<serde_json::Value>,
    #[serde(default)]
    pub skills: Vec<serde_json::Value>,
    #[serde(default)]
    pub pasted: Vec<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
}

impl PromptEntry {
    fn new(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            ..Self::default()
        }
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptHistory {
    pub entries: Vec<String>,
    pub frecency: std::collections::BTreeMap<String, u64>,
    pub stash: Vec<String>,
    pub cursor: usize,
}

fn history_path() -> std::path::PathBuf {
    paths::state_dir().join("prompt-history.jsonl")
}

fn stash_path() -> std::path::PathBuf {
    paths::state_dir().join("tui/prompt-stash.json")
}

impl PromptHistory {
    pub fn load() -> Self {
        let entries = std::fs::read_to_string(history_path())
            .unwrap_or_default()
            .lines()
            .filter_map(|line| serde_json::from_str::<PromptEntry>(line).ok())
            .map(|entry| entry.text)
            .collect::<Vec<_>>();
        let mut frecency = std::collections::BTreeMap::new();
        for entry in &entries {
            *frecency.entry(entry.clone()).or_default() += 1;
        }
        let stash = std::fs::read_to_string(stash_path())
            .ok()
            .and_then(|text| serde_json::from_str::<Vec<String>>(&text).ok())
            .unwrap_or_default();
        let cursor = entries.len();
        Self { entries, frecency, stash, cursor }
    }

    fn flush(&self) {
        let path = history_path();
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let text = self
            .entries
            .iter()
            .map(|entry| serde_json::to_string(&PromptEntry::new(entry)).unwrap_or_default())
            .collect::<Vec<_>>()
            .join("\n");
        let _ = std::fs::write(path, if text.is_empty() { text } else { format!("{text}\n") });
        if let Some(parent) = stash_path().parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(&self.stash) {
            let _ = std::fs::write(stash_path(), text);
        }
    }

    pub fn save(&self) {
        self.flush();
    }

    pub fn push(&mut self, entry: &str) {
        if entry.is_empty() {
            return;
        }
        if self.entries.last().map(String::as_str) == Some(entry) {
            self.cursor = self.entries.len();
            return;
        }
        self.entries.push(entry.to_owned());
        if self.entries.len() > MAX_HISTORY_ENTRIES {
            self.entries.remove(0);
        }
        *self.frecency.entry(entry.to_owned()).or_default() += 1;
        self.cursor = self.entries.len();
        self.flush();
    }

    pub fn previous(&mut self) -> Option<String> {
        if self.entries.is_empty() {
            return None;
        }
        self.cursor = self.cursor.saturating_sub(1);
        self.entries.get(self.cursor).cloned()
    }

    pub fn next(&mut self) -> Option<String> {
        if self.cursor + 1 < self.entries.len() {
            self.cursor += 1;
            self.entries.get(self.cursor).cloned()
        } else {
            self.cursor = self.entries.len();
            None
        }
    }

    pub fn stash_push(&mut self, text: &str) {
        self.stash.push(text.to_owned());
        self.flush();
    }

    pub fn stash_pop(&mut self) -> Option<String> {
        let entry = self.stash.pop();
        self.flush();
        entry
    }

    pub fn recent(&self, limit: usize) -> Vec<String> {
        let mut ranked: Vec<(u64, String)> = self
            .frecency
            .iter()
            .map(|(text, count)| (*count, text.clone()))
            .collect();
        ranked.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        ranked.into_iter().take(limit).map(|(_, text)| text).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::{history_path, PromptEntry, PromptHistory};

    #[test]
    fn tolerates_invalid_history_files() {
        let path = history_path();
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, "not json\n{broken\n").unwrap();
        let history = PromptHistory::load();
        assert!(history.entries.is_empty());
        assert!(history.frecency.is_empty());
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn uses_ts_prompt_info_shape() {
        let entry = PromptEntry::new("hello");
        let json = serde_json::to_string(&entry).unwrap();
        assert!(json.contains("\"text\":\"hello\""));
        assert!(json.contains("\"pasted\":[]"));
        assert!(json.contains("\"files\":[]"));
    }
}
