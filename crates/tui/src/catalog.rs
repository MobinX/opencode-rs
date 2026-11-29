//! Model catalog and per-user model preferences.
//!
//! Mirrors `dialog-model.tsx` / `model-options.tsx` / `model-preference.ts`:
//! the catalog comes from the models.dev cache (with a curated fallback), and
//! recents, favorites, variants and speeds are stored in a JSON document under
//! the shared state directory.

use opencode_util::paths;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub id: String,
    pub provider_id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default, rename = "toolCall")]
    pub tool_call: bool,
    #[serde(default)]
    pub reasoning: bool,
}

impl ModelInfo {
    pub fn key(&self) -> String {
        format!("{}/{}", self.provider_id, self.id)
    }
}

/// A compact fallback covering the providers shipped by the TS client. The
/// dynamic cache (`opencode-models.json`) takes precedence when present.
const FALLBACK: &[(&str, &str)] = &[
    ("anthropic", "claude-sonnet-4-5"),
    ("anthropic", "claude-opus-4-1"),
    ("anthropic", "claude-haiku-4-5"),
    ("openai", "gpt-5"),
    ("openai", "gpt-5-mini"),
    ("openai", "gpt-4.1"),
    ("gemini", "gemini-2.5-pro"),
    ("gemini", "gemini-2.5-flash"),
    ("openrouter", "anthropic/claude-sonnet-4.5"),
    ("openrouter", "openai/gpt-5"),
    ("groq", "llama-3.3-70b-versatile"),
    ("bedrock", "anthropic.claude-sonnet-4-5-20250929-v1:0"),
    ("mock", "mock"),
];

pub fn catalog() -> Vec<ModelInfo> {
    // Snapshot tests pin the curated fallback so their output does not depend
    // on a models.dev cache that happens to exist on the test machine.
    if std::env::var_os("OPENCODE_TUI_SNAPSHOT").is_some() {
        return fallback_catalog();
    }
    let path = paths::state_dir().join("opencode-models.json");
    let cached: Vec<ModelInfo> = std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    if !cached.is_empty() {
        return cached;
    }
    fallback_catalog()
}

fn fallback_catalog() -> Vec<ModelInfo> {
    FALLBACK
        .iter()
        .map(|(provider, id)| ModelInfo {
            id: (*id).to_owned(),
            provider_id: (*provider).to_owned(),
            name: (*id).to_owned(),
            tool_call: true,
            reasoning: false,
        })
        .collect()
}

/// All model ids as `provider/model`, sorted and deduplicated.
pub fn keys() -> Vec<String> {
    let mut models: Vec<String> = catalog().into_iter().map(|model| model.key()).collect();
    models.sort();
    models.dedup();
    models
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelPreference {
    #[serde(default)]
    pub recent: Vec<String>,
    #[serde(default)]
    pub favorite: Vec<String>,
    #[serde(default)]
    pub variant: BTreeMap<String, String>,
    #[serde(default)]
    pub speed: BTreeMap<String, String>,
}

impl ModelPreference {
    pub fn load() -> Self {
        let path = paths::state_dir().join("model-preference.json");
        std::fs::read_to_string(path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) {
        // Unit tests exercise preference logic in memory; writing to the
        // shared state directory would pollute other test processes.
        if cfg!(test) {
            return;
        }
        let path = paths::state_dir().join("model-preference.json");
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        if let Ok(text) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(path, text);
        }
    }

    pub fn select(&mut self, key: &str) {
        self.recent.retain(|item| item != key);
        self.recent.insert(0, key.to_owned());
        self.recent.truncate(10);
        self.save();
    }

    pub fn toggle_favorite(&mut self, key: &str) {
        if let Some(index) = self.favorite.iter().position(|item| item == key) {
            self.favorite.remove(index);
        } else {
            self.favorite.push(key.to_owned());
        }
        self.save();
    }

    pub fn is_favorite(&self, key: &str) -> bool {
        self.favorite.iter().any(|item| item == key)
    }

    pub fn cycle_recent(&self, current: &str, reverse: bool) -> Option<String> {
        if self.recent.is_empty() {
            return None;
        }
        let index = self.recent.iter().position(|item| item == current)?;
        let next = if reverse {
            (index + self.recent.len() - 1) % self.recent.len()
        } else {
            (index + 1) % self.recent.len()
        };
        self.recent.get(next).cloned()
    }

    pub fn cycle_favorite(&self, current: &str) -> Option<String> {
        if self.favorite.is_empty() {
            return None;
        }
        let index = self
            .favorite
            .iter()
            .position(|item| item == current)
            .unwrap_or(usize::MAX);
        let next = if index == usize::MAX { 0 } else { (index + 1) % self.favorite.len() };
        self.favorite.get(next).cloned()
    }

    pub fn variant(&self, key: &str) -> Option<&str> {
        self.variant.get(key).map(String::as_str).filter(|v| *v != "default")
    }

    pub fn cycle_variant(&mut self, key: &str, variants: &[String]) -> Option<String> {
        let named: Vec<String> = variants
            .iter()
            .filter(|variant| variant.as_str() != "default")
            .cloned()
            .collect();
        if named.is_empty() {
            return None;
        }
        let current = self.variant(key).unwrap_or("");
        let next = match named.iter().position(|variant| variant == current) {
            None => Some(named[0].clone()),
            Some(index) if index + 1 == named.len() => None,
            Some(index) => Some(named[index + 1].clone()),
        };
        match &next {
            Some(value) => {
                self.variant.insert(key.to_owned(), value.clone());
            }
            None => {
                self.variant.insert(key.to_owned(), "default".to_owned());
            }
        }
        self.save();
        next
    }
}

/// Labels shown by the model dialog: favorites, recents and the full catalog.
/// Search filters by fuzzy substring across provider and model name.
pub fn dialog_labels(preference: &ModelPreference, query: &str) -> Vec<String> {
    let query = query.trim().to_lowercase();
    let all = keys();
    let mut labels = Vec::new();
    if query.is_empty() && !preference.favorite.is_empty() {
        labels.push("─ Favorites ".to_owned());
        for key in &preference.favorite {
            if all.contains(key) {
                labels.push(format!("★ {key}"));
            }
        }
    }
    if query.is_empty() && !preference.recent.is_empty() {
        labels.push("─ Recent ".to_owned());
        for key in &preference.recent {
            if all.contains(key) && !preference.favorite.contains(key) {
                labels.push(format!("↺ {key}"));
            }
        }
    }
    for key in all {
        if query.is_empty()
            || key.to_lowercase().contains(&query)
            || opencode_ui::keymap::fold(&key).contains(&opencode_ui::keymap::fold(&query))
        {
            labels.push(key);
        }
    }
    labels
}

/// Strip the section markers used by `dialog_labels` back to a model id.
pub fn key_from_label(label: &str) -> String {
    label
        .trim_start_matches('★')
        .trim_start_matches('↺')
        .trim()
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::{dialog_labels, key_from_label, ModelPreference};

    #[test]
    fn preferences_round_trip_in_memory() {
        let mut preference = ModelPreference::default();
        preference.select("mock/mock");
        assert_eq!(preference.recent, vec!["mock/mock"]);
        preference.toggle_favorite("mock/mock");
        assert!(preference.is_favorite("mock/mock"));
        assert_eq!(
            preference.cycle_recent("mock/mock", false),
            Some("mock/mock".to_owned())
        );
    }

    #[test]
    fn dialog_sections_and_search() {
        let mut preference = ModelPreference::default();
        preference.select("mock/mock");
        preference.toggle_favorite("mock/mock");
        let labels = dialog_labels(&preference, "");
        assert!(labels.iter().any(|label| label.contains("Favorites")));
        assert!(labels.iter().any(|label| label.contains("Recent")));
        let filtered = dialog_labels(&preference, "mock");
        assert!(filtered.iter().all(|label| !label.starts_with("─")));
        assert_eq!(key_from_label("★ mock/mock"), "mock/mock");
    }
}
