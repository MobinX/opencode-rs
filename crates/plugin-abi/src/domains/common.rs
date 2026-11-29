//! Shared context values: app/location/options and the JSON editors used by
//! the simpler transform domains.

use crate::error::Error;
use crate::hooks::HookStore;
use crate::registration::Registration;
use serde_json::{Map, Value};

/// `ctx.options` — `PluginOptions = Readonly<Record<string, any>>`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Options {
    value: Value,
}

impl Options {
    pub fn new(value: Value) -> Self {
        Self { value }
    }

    pub fn from_pairs(pairs: impl IntoIterator<Item = (String, Value)>) -> Self {
        Self {
            value: Value::Object(pairs.into_iter().collect()),
        }
    }

    pub fn get(&self, key: &str) -> Option<&Value> {
        self.value.get(key)
    }

    pub fn get_owned(&self, key: &str) -> Option<Value> {
        self.value.get(key).cloned()
    }

    pub fn string(&self, key: &str) -> Option<String> {
        self.get(key).and_then(Value::as_str).map(str::to_owned)
    }

    pub fn bool(&self, key: &str) -> Option<bool> {
        self.get(key).and_then(Value::as_bool)
    }

    pub fn number(&self, key: &str) -> Option<f64> {
        self.get(key).and_then(Value::as_f64)
    }

    pub fn set(&mut self, key: impl Into<String>, value: Value) {
        if !self.value.is_object() {
            self.value = Value::Object(Map::new());
        }
        self.value
            .as_object_mut()
            .expect("just set to an object")
            .insert(key.into(), value);
    }

    pub fn merge(&mut self, value: Value) {
        match (&mut self.value, value) {
            (Value::Object(left), Value::Object(right)) => left.extend(right),
            (_, value) => self.value = value,
        }
    }

    pub fn as_value(&self) -> &Value {
        &self.value
    }

    pub fn into_value(self) -> Value {
        self.value
    }

    pub fn len(&self) -> usize {
        self.value.as_object().map(Map::len).unwrap_or(0)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// `app.ts` plus the native channel.
#[derive(Clone, Debug, PartialEq)]
pub struct App {
    pub name: String,
    pub version: String,
    pub channel: String,
}

impl Default for App {
    fn default() -> Self {
        Self {
            name: "opencode".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            channel: "native".into(),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProjectInfo {
    pub id: String,
    pub directory: String,
    pub canonical: String,
}

/// `Location.Info`, decoded from JSON by the host when available.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LocationInfo {
    pub directory: String,
    pub workspace_id: Option<String>,
    pub project: ProjectInfo,
}

impl LocationInfo {
    pub fn from_json(value: &Value) -> Self {
        let directory = value
            .get("directory")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned();
        let workspace_id = value
            .get("workspaceID")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let project = value.get("project").cloned().unwrap_or_default();
        Self {
            directory,
            workspace_id,
            project: ProjectInfo {
                id: project.get("id").and_then(Value::as_str).unwrap_or_default().to_owned(),
                directory: project
                    .get("directory")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
                canonical: project
                    .get("canonical")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned(),
            },
        }
    }
}

/// A JSON object editor shared by `agent`, `integration`, `mcp`, `reference`,
/// `skill`, `vcs` and `websearch` transforms.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ValueEditor {
    items: Vec<Value>,
    default_id: Option<String>,
}

fn value_id(value: &Value) -> Option<String> {
    value
        .get("id")
        .or_else(|| value.get("name"))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

impl ValueEditor {
    pub fn from_items(items: Vec<Value>) -> Self {
        Self {
            items,
            default_id: None,
        }
    }

    pub fn list(&self) -> Vec<Value> {
        self.items.clone()
    }

    pub fn get(&self, id: &str) -> Option<Value> {
        self.items.iter().find(|item| value_id(item).as_deref() == Some(id)).cloned()
    }

    pub fn add(&mut self, item: Value) {
        self.items.push(item);
    }

    /// Missing IDs are ignored, like `ToolEditor.update`.
    pub fn update<F>(&mut self, id: &str, update: F)
    where
        F: FnOnce(&mut Value),
    {
        if let Some(item) = self.items.iter_mut().find(|item| value_id(item).as_deref() == Some(id)) {
            update(item);
        }
    }

    pub fn remove(&mut self, id: &str) -> Option<Value> {
        let position = self
            .items
            .iter()
            .position(|item| value_id(item).as_deref() == Some(id))?;
        Some(self.items.remove(position))
    }

    pub fn default(&self) -> Option<String> {
        self.default_id.clone()
    }

    pub fn set_default(&mut self, id: Option<String>) {
        self.default_id = id;
    }

    pub fn set_items(&mut self, items: Vec<Value>) {
        self.items = items;
    }
}

/// A hook-only domain for APIs without a native implementation (`aisdk`,
/// `shell`, `credential`, `session`, `generate`, ...).
#[derive(Clone, Default)]
pub struct HookDomain {
    hooks: HookStore<Value>,
}

impl HookDomain {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn hook<F>(&self, name: &str, callback: F) -> Result<Registration, Error>
    where
        F: Fn(&Value) -> Result<(), Error> + Send + Sync + 'static,
    {
        match name {
            "" => Err(Error::InvalidInput("hook name is empty".into())),
            _ => {
                let hook_name = name.to_owned();
                Ok(self.hooks.add(move |input| {
                    let mut event = input.clone();
                    if !event.is_object() {
                        event = serde_json::json!({});
                    }
                    if let Some(object) = event.as_object_mut() {
                        object.insert("hook".into(), Value::String(hook_name.clone()));
                    }
                    callback(&event)
                }))
            }
        }
    }

    pub fn invoke(&self, input: Value) -> Result<(), Error> {
        self.hooks.invoke(&input)
    }

    pub fn len(&self) -> usize {
        self.hooks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl std::fmt::Debug for HookDomain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("HookDomain").field("hooks", &self.len()).finish()
    }
}

/// `PluginApi.list` entry: plugin identity is the definition id, not a tool
/// name (PL22).
#[derive(Clone, Debug, PartialEq)]
pub struct PluginInfo {
    pub id: String,
    pub name: String,
    pub tools: Vec<String>,
    pub version: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct PluginDomain {
    entries: std::sync::Arc<std::sync::RwLock<Vec<PluginInfo>>>,
}

impl PluginDomain {
    pub fn new(entries: Vec<PluginInfo>) -> Self {
        Self {
            entries: std::sync::Arc::new(std::sync::RwLock::new(entries)),
        }
    }

    pub fn set(&self, entries: Vec<PluginInfo>) {
        *self.entries.write().unwrap_or_else(|e| e.into_inner()) = entries;
    }

    pub fn list(&self) -> Vec<PluginInfo> {
        self.entries.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn get(&self, id: &str) -> Option<PluginInfo> {
        self.list().into_iter().find(|entry| entry.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn options_are_an_ordered_json_record() {
        let mut options = Options::from_pairs([("name".into(), json!("example"))]);
        options.set("enabled", json!(true));
        assert_eq!(options.string("name").as_deref(), Some("example"));
        assert_eq!(options.bool("enabled"), Some(true));
        assert_eq!(options.len(), 2);
    }

    #[test]
    fn value_editor_updates_and_disposes() {
        let mut editor = ValueEditor::from_items(vec![json!({"id": "a", "name": "A"})]);
        editor.add(json!({"id": "b"}));
        editor.update("a", |item| {
            item["name"] = json!("renamed");
        });
        assert_eq!(editor.get("a").unwrap()["name"], json!("renamed"));
        assert!(editor.remove("b").is_some());
        assert!(editor.remove("missing").is_none());
    }
}
