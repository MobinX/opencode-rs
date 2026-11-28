//! Prompt history, stash and frecency (`packages/tui/src/history.ts`).

use opencode_util::paths;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptHistory {
    pub entries: Vec<String>,
    pub frecency: std::collections::BTreeMap<String, u64>,
    pub stash: Vec<String>,
    pub cursor: usize,
}

impl PromptHistory {
    pub fn load() -> Self {
        let path = paths::state_dir().join("tui").join("prompt.json");
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        let path = paths::state_dir().join("tui").join("prompt.json");
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let temp = path.with_extension("json.tmp");
            if std::fs::write(&temp, text).is_ok() {
                let _ = std::fs::rename(&temp, path);
            }
        }
    }

    pub fn push(&mut self, entry: &str) {
        if entry.is_empty() {
            return;
        }
        self.entries.push(entry.to_owned());
        *self.frecency.entry(entry.to_owned()).or_default() += 1;
        self.cursor = self.entries.len();
        self.save();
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
        self.save();
    }

    pub fn stash_pop(&mut self) -> Option<String> {
        let entry = self.stash.pop();
        self.save();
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
    use super::PromptHistory;
    use std::io::Write;

    #[test]
    fn tolerates_invalid_history_files() {
        let path = opencode_util::paths::state_dir().join("tui/prompt.json");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let mut file = std::fs::File::create(&path).unwrap();
        file.write_all(b"not json").unwrap();
        drop(file);
        let history = PromptHistory::load();
        assert!(history.entries.is_empty());
        assert!(history.frecency.is_empty());
        let _ = std::fs::remove_file(&path);
    }
}
