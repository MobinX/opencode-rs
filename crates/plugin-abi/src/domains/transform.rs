//! Stateful transform domains: provider, model, command and worktree, plus
//! the JSON-backed aliases for the other transformable domains.

use crate::domains::common::ValueEditor;
use crate::error::Error;
use crate::hooks::TransformDomain;
use crate::registration::Registration;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::Arc;

/// `AgentDomain` and the other simple transform domains.
pub type AgentEditor = ValueEditor;
pub type IntegrationEditor = ValueEditor;
pub type McpEditor = ValueEditor;
pub type ReferenceEditor = ValueEditor;
pub type SkillEditor = ValueEditor;
pub type VcsEditor = ValueEditor;
pub type WebSearchEditor = ValueEditor;
pub type AgentDomain = TransformDomain<AgentEditor>;
pub type IntegrationDomain = TransformDomain<IntegrationEditor>;
pub type McpDomain = TransformDomain<McpEditor>;
pub type ReferenceDomain = TransformDomain<ReferenceEditor>;
pub type SkillDomain = TransformDomain<SkillEditor>;
pub type VcsDomain = TransformDomain<VcsEditor>;
pub type WebSearchDomain = TransformDomain<WebSearchEditor>;

/// `ProviderRecord` from `effect/provider.ts`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProviderRecord {
    pub provider: Value,
    pub models: BTreeMap<String, Value>,
    pub source_connection: Option<Value>,
}

fn id_of(value: &Value) -> Option<String> {
    value
        .get("id")
        .or_else(|| value.get("providerID"))
        .or_else(|| value.get("name"))
        .and_then(Value::as_str)
        .map(str::to_owned)
}

impl ProviderRecord {
    pub fn new(info: Value, models: Vec<Value>) -> Self {
        let mut record = Self {
            provider: info,
            ..Self::default()
        };
        for model in models {
            if let Some(id) = id_of(&model) {
                record.models.insert(id, model);
            }
        }
        record
    }

    pub fn provider_id(&self) -> Option<String> {
        id_of(&self.provider)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProviderEditor {
    pub records: Vec<ProviderRecord>,
}

/// `editor.models` in TS, exposed as a view so call sites keep the shape.
pub struct ProviderModels<'a>(&'a mut ProviderEditor);

impl ProviderModels<'_> {
    pub fn set(&mut self, provider_id: &str, models: Vec<Value>) {
        if let Some(record) = self.0.records.iter_mut().find(|record| record.provider_id().as_deref() == Some(provider_id)) {
            record.models.clear();
            for model in models {
                if let Some(id) = id_of(&model) {
                    record.models.insert(id, model);
                }
            }
        }
    }

    pub fn update<F>(&mut self, provider_id: &str, model_id: &str, update: F)
    where
        F: FnOnce(&mut Value),
    {
        if let Some(model) = self.0.records.iter_mut().find(|r| r.provider_id().as_deref() == Some(provider_id)).and_then(|r| r.models.get_mut(model_id)) {
            update(model);
        }
    }

    pub fn remove(&mut self, provider_id: &str, model_id: &str) -> Option<Value> {
        self.0
            .records
            .iter_mut()
            .find(|r| r.provider_id().as_deref() == Some(provider_id))?
            .models
            .remove(model_id)
    }
}

impl ProviderEditor {
    pub fn list(&self) -> Vec<ProviderRecord> {
        self.records.clone()
    }

    pub fn get(&self, provider_id: &str) -> Option<ProviderRecord> {
        self.records
            .iter()
            .find(|record| record.provider_id().as_deref() == Some(provider_id))
            .cloned()
    }

    /// Registers a provider definition and its immutable model sources.
    pub fn add(&mut self, info: Value, models: Vec<Value>, source_connection: Option<Value>) {
        let mut record = ProviderRecord::new(info, models);
        record.source_connection = source_connection;
        if let Some(id) = record.provider_id() {
            self.records.retain(|existing| existing.provider_id().as_deref() != Some(&id));
        }
        self.records.push(record);
    }

    pub fn update<F>(&mut self, provider_id: &str, update: F)
    where
        F: FnOnce(&mut Value),
    {
        if let Some(record) = self.records.iter_mut().find(|record| record.provider_id().as_deref() == Some(provider_id)) {
            update(&mut record.provider);
        }
    }

    pub fn remove(&mut self, provider_id: &str) -> Option<ProviderRecord> {
        let position = self
            .records
            .iter()
            .position(|record| record.provider_id().as_deref() == Some(provider_id))?;
        Some(self.records.remove(position))
    }

    pub fn models(&mut self) -> ProviderModels<'_> {
        ProviderModels(self)
    }
}

/// `ctx.provider.transform`, `ctx.provider.reload` and `ctx.provider.list`.
#[derive(Clone, Default)]
pub struct ProviderDomain {
    inner: TransformDomain<ProviderEditor>,
}

impl ProviderDomain {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_source<F>(&self, source: F)
    where
        F: Fn() -> ProviderEditor + Send + Sync + 'static,
    {
        self.inner.set_source(source);
    }

    pub fn transform<F>(&self, callback: F) -> Registration
    where
        F: Fn(&mut ProviderEditor) + Send + Sync + 'static,
    {
        self.inner.transform(callback)
    }

    pub fn reload(&self) -> Result<(), Error> {
        self.inner.reload()
    }

    pub async fn reload_async(&self) -> Result<(), Error> {
        self.inner.reload_async().await
    }

    pub fn list(&self) -> Vec<ProviderRecord> {
        self.inner.with_editor(|editor| editor.list())
    }

    pub fn get(&self, provider_id: &str) -> Option<ProviderRecord> {
        self.inner.with_editor(|editor| editor.get(provider_id))
    }

    pub fn generation(&self) -> u64 {
        self.inner.generation()
    }
}

impl std::fmt::Debug for ProviderDomain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ProviderDomain").field("generation", &self.generation()).finish()
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ModelEditor {
    pub models: Vec<Value>,
    pub default_model: Option<(String, String)>,
    pub providers: Vec<ProviderRecord>,
}

pub struct ModelDefault<'a>(&'a mut ModelEditor);

impl ModelDefault<'_> {
    pub fn get(&self) -> Option<(String, String)> {
        self.0.default_model.clone()
    }

    pub fn set(&mut self, provider_id: impl Into<String>, model_id: impl Into<String>) {
        self.0.default_model = Some((provider_id.into(), model_id.into()));
    }
}

pub struct ModelProviderView<'a>(&'a ModelEditor);

impl ModelProviderView<'_> {
    pub fn list(&self) -> Vec<ProviderRecord> {
        self.0.providers.clone()
    }

    pub fn get(&self, provider_id: &str) -> Option<ProviderRecord> {
        self.0
            .providers
            .iter()
            .find(|record| record.provider_id().as_deref() == Some(provider_id))
            .cloned()
    }
}

impl ModelEditor {
    pub fn list(&self, provider_id: Option<&str>) -> Vec<Value> {
        self.models
            .iter()
            .filter(|model| match provider_id {
                None => true,
                Some(id) => model.get("providerID").and_then(Value::as_str) == Some(id),
            })
            .cloned()
            .collect()
    }

    pub fn get(&self, provider_id: &str, model_id: &str) -> Option<Value> {
        self.models.iter().find(|model| {
            model.get("providerID").and_then(Value::as_str) == Some(provider_id)
                && id_of(model).as_deref() == Some(model_id)
        }).cloned()
    }

    pub fn update<F>(&mut self, provider_id: &str, model_id: &str, update: F)
    where
        F: FnOnce(&mut Value),
    {
        if let Some(model) = self.models.iter_mut().find(|model| {
            model.get("providerID").and_then(Value::as_str) == Some(provider_id)
                && id_of(model).as_deref() == Some(model_id)
        }) {
            update(model);
        }
    }

    pub fn remove(&mut self, provider_id: &str, model_id: &str) -> Option<Value> {
        let position = self.models.iter().position(|model| {
            model.get("providerID").and_then(Value::as_str) == Some(provider_id)
                && id_of(model).as_deref() == Some(model_id)
        })?;
        Some(self.models.remove(position))
    }

    pub fn default_editor(&mut self) -> ModelDefault<'_> {
        ModelDefault(self)
    }

    pub fn provider_view(&self) -> ModelProviderView<'_> {
        ModelProviderView(self)
    }
}

#[derive(Clone, Default)]
pub struct ModelDomain {
    inner: TransformDomain<ModelEditor>,
}

impl ModelDomain {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_source<F>(&self, source: F)
    where
        F: Fn() -> ModelEditor + Send + Sync + 'static,
    {
        self.inner.set_source(source);
    }

    pub fn transform<F>(&self, callback: F) -> Registration
    where
        F: Fn(&mut ModelEditor) + Send + Sync + 'static,
    {
        self.inner.transform(callback)
    }

    pub fn reload(&self) -> Result<(), Error> {
        self.inner.reload()
    }

    pub async fn reload_async(&self) -> Result<(), Error> {
        self.inner.reload_async().await
    }

    pub fn list(&self, provider_id: Option<&str>) -> Vec<Value> {
        self.inner.with_editor(|editor| editor.list(provider_id))
    }

    pub fn get(&self, provider_id: &str, model_id: &str) -> Option<Value> {
        self.inner.with_editor(|editor| editor.get(provider_id, model_id))
    }

    pub fn generation(&self) -> u64 {
        self.inner.generation()
    }
}

impl std::fmt::Debug for ModelDomain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ModelDomain").field("generation", &self.generation()).finish()
    }
}

/// `CommandInvocation` from `effect/command.ts`.
#[derive(Clone, Debug, Default)]
pub struct CommandInvocation {
    pub session_id: String,
    pub prompt: Value,
    pub delivery: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CommandOutcome {
    /// `false` passes the key through, like TS `KeymapCommand.run`.
    pub handled: bool,
}

pub type CommandRun = Arc<dyn Fn(CommandInvocation) -> Result<CommandOutcome, Error> + Send + Sync>;

#[derive(Clone)]
pub struct CommandDefinition {
    pub name: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub group: Option<String>,
    pub slash: Option<String>,
    pub aliases: Vec<String>,
    pub keybind: Option<String>,
    pub palette: bool,
    pub enabled: bool,
    pub arguments: bool,
    pub run: CommandRun,
}

impl CommandDefinition {
    pub fn new<F>(name: impl Into<String>, run: F) -> Self
    where
        F: Fn(CommandInvocation) -> Result<CommandOutcome, Error> + Send + Sync + 'static,
    {
        Self {
            name: name.into(),
            title: None,
            description: None,
            group: None,
            slash: None,
            aliases: Vec::new(),
            keybind: None,
            palette: true,
            enabled: true,
            arguments: false,
            run: Arc::new(run),
        }
    }

    pub fn slash(mut self, name: impl Into<String>) -> Self {
        self.slash = Some(name.into());
        self
    }

    pub fn keybind(mut self, keybind: impl Into<String>) -> Self {
        self.keybind = Some(keybind.into());
        self
    }

    pub fn to_json(&self) -> Value {
        let mut object = serde_json::Map::new();
        object.insert("name".into(), json!(self.name));
        if let Some(title) = &self.title {
            object.insert("title".into(), json!(title));
        }
        if let Some(description) = &self.description {
            object.insert("description".into(), json!(description));
        }
        if let Some(group) = &self.group {
            object.insert("group".into(), json!(group));
        }
        if let Some(slash) = &self.slash {
            object.insert("slash".into(), json!(slash));
        }
        if let Some(keybind) = &self.keybind {
            object.insert("bind".into(), json!(keybind));
        }
        object.insert("enabled".into(), json!(self.enabled));
        Value::Object(object)
    }
}

impl std::fmt::Debug for CommandDefinition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommandDefinition")
            .field("name", &self.name)
            .field("slash", &self.slash)
            .field("keybind", &self.keybind)
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, Default)]
pub struct CommandEditor {
    pub commands: Vec<CommandDefinition>,
}

impl CommandEditor {
    pub fn add(&mut self, definition: CommandDefinition) {
        self.commands.push(definition);
    }

    pub fn list(&self) -> Vec<CommandDefinition> {
        self.commands.clone()
    }

    pub fn get(&self, name: &str) -> Option<CommandDefinition> {
        self.commands.iter().find(|command| command.name == name).cloned()
    }

    pub fn remove(&mut self, name: &str) -> Option<CommandDefinition> {
        let position = self.commands.iter().position(|command| command.name == name)?;
        Some(self.commands.remove(position))
    }
}

#[derive(Clone, Default)]
pub struct CommandDomain {
    inner: TransformDomain<CommandEditor>,
}

impl CommandDomain {
    pub fn transform<F>(&self, callback: F) -> Registration
    where
        F: Fn(&mut CommandEditor) + Send + Sync + 'static,
    {
        self.inner.transform(callback)
    }

    pub fn reload(&self) -> Result<(), Error> {
        self.inner.reload()
    }

    pub async fn reload_async(&self) -> Result<(), Error> {
        self.inner.reload_async().await
    }

    pub fn list(&self) -> Vec<CommandDefinition> {
        self.inner.with_editor(|editor| editor.list())
    }

    /// Resolve a slash name or alias and run the command.
    pub fn dispatch(&self, name: &str, input: CommandInvocation) -> Result<CommandOutcome, Error> {
        let commands = self.list();
        let command = commands.iter().find(|command| {
            command.name == name
                || command.slash.as_deref() == Some(name)
                || command.aliases.iter().any(|alias| alias == name)
        });
        match command {
            Some(command) if command.enabled => (command.run)(input),
            Some(_) => Ok(CommandOutcome::default()),
            None => Err(Error::NotFound(format!("command {name}"))),
        }
    }
}

impl std::fmt::Debug for CommandDomain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CommandDomain").field("generation", &self.inner.generation()).finish()
    }
}

/// Worktree types from `worktree.ts` and `effect/worktree.ts`.
#[derive(Clone, Debug, PartialEq)]
pub struct WorktreeCreateInput {
    pub source_directory: String,
    pub directory: String,
    pub branch: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorktreeRemoveInput {
    pub directory: String,
    pub force: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct WorktreeResult {
    pub directory: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WorktreeType {
    #[default]
    Root,
    Worktree,
}

impl WorktreeType {
    pub fn as_str(self) -> &'static str {
        match self {
            WorktreeType::Root => "root",
            WorktreeType::Worktree => "worktree",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct WorktreeEntry {
    pub directory: String,
    pub entry_type: WorktreeType,
}

#[derive(Clone)]
pub struct WorktreeDefinition {
    pub id: String,
    pub create: Arc<dyn Fn(WorktreeCreateInput) -> Result<WorktreeResult, Error> + Send + Sync>,
    pub remove: Arc<dyn Fn(WorktreeRemoveInput) -> Result<(), Error> + Send + Sync>,
    pub list: Arc<dyn Fn(String) -> Result<Vec<WorktreeEntry>, Error> + Send + Sync>,
}

impl std::fmt::Debug for WorktreeDefinition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorktreeDefinition").field("id", &self.id).finish_non_exhaustive()
    }
}

#[derive(Clone, Debug, Default)]
pub struct WorktreeEditor {
    pub definitions: Vec<WorktreeDefinition>,
    pub active: Option<String>,
}

impl WorktreeEditor {
    /// Registering a strategy selects it as default; the last active wins.
    pub fn add(&mut self, definition: WorktreeDefinition) {
        self.active = Some(definition.id.clone());
        self.definitions.push(definition);
    }

    pub fn list(&self) -> Vec<WorktreeDefinition> {
        self.definitions.clone()
    }
}

#[derive(Clone, Default)]
pub struct WorktreeDomain {
    inner: TransformDomain<WorktreeEditor>,
}

impl WorktreeDomain {
    pub fn transform<F>(&self, callback: F) -> Registration
    where
        F: Fn(&mut WorktreeEditor) + Send + Sync + 'static,
    {
        self.inner.transform(callback)
    }

    pub fn reload(&self) -> Result<(), Error> {
        self.inner.reload()
    }

    pub async fn reload_async(&self) -> Result<(), Error> {
        self.inner.reload_async().await
    }

    pub fn strategies(&self) -> Vec<WorktreeDefinition> {
        self.inner.with_editor(|editor| editor.list())
    }

    fn active(&self) -> Result<WorktreeDefinition, Error> {
        let editor = self.inner.snapshot();
        let id = editor
            .active
            .as_deref()
            .ok_or_else(|| Error::NotFound("no worktree strategy registered".into()))?;
        editor
            .definitions
            .iter()
            .rev()
            .find(|strategy| strategy.id == id)
            .cloned()
            .ok_or_else(|| Error::NotFound(format!("worktree strategy {id}")))
    }

    pub fn create(&self, input: WorktreeCreateInput) -> Result<WorktreeResult, Error> {
        (self.active()?.create)(input)
    }

    pub fn remove(&self, input: WorktreeRemoveInput) -> Result<(), Error> {
        (self.active()?.remove)(input)
    }

    pub fn list(&self, source_directory: String) -> Result<Vec<WorktreeEntry>, Error> {
        (self.active()?.list)(source_directory)
    }
}

impl std::fmt::Debug for WorktreeDomain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WorktreeDomain").field("generation", &self.inner.generation()).finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn provider_and_model_transforms_reload_in_order() {
        let providers = ProviderDomain::new();
        providers.set_source(|| {
            let mut editor = ProviderEditor::default();
            editor.add(json!({"id": "openai", "name": "OpenAI"}), vec![json!({"id": "gpt", "providerID": "openai"})], None);
            editor
        });
        let models = ModelDomain::new();
        models.set_source(|| {
            let mut editor = ModelEditor::default();
            editor.models.push(json!({"id": "gpt", "providerID": "openai", "cost": 1}));
            editor
        });
        let _provider_registration = providers.transform(|editor| {
            editor.update("openai", |provider| provider["name"] = json!("Renamed"));
        });
        let model_registration = models.transform(|editor| {
            editor.update("openai", "gpt", |model| model["cost"] = json!(20));
            editor.default_editor().set("openai", "gpt");
        });
        assert_eq!(providers.get("openai").unwrap().provider["name"], json!("Renamed"));
        assert_eq!(models.get("openai", "gpt").unwrap()["cost"], json!(20));
        assert_eq!(models.list(Some("openai")).len(), 1);
        model_registration.dispose_blocking().unwrap();
        models.reload().unwrap();
        assert_eq!(models.get("openai", "gpt").unwrap()["cost"], json!(1));
        assert!(providers.get("openai").is_some());
    }

    #[test]
    fn last_worktree_strategy_wins() {
        let domain = WorktreeDomain::default();
        let first = domain.transform(|editor| {
            editor.add(WorktreeDefinition {
                id: "a".into(),
                create: Arc::new(|_| Ok(WorktreeResult { directory: "a".into() })),
                remove: Arc::new(|_| Ok(())),
                list: Arc::new(|_| Ok(vec![])),
            });
        });
        let _second = domain.transform(|editor| {
            editor.add(WorktreeDefinition {
                id: "b".into(),
                create: Arc::new(|_| Ok(WorktreeResult { directory: "b".into() })),
                remove: Arc::new(|_| Ok(())),
                list: Arc::new(|_| Ok(vec![])),
            });
        });
        assert_eq!(domain.create(WorktreeCreateInput {
            source_directory: "/src".into(),
            directory: "/dst".into(),
            branch: None,
        }).unwrap().directory, "b");
        first.dispose_blocking().unwrap();
        domain.reload().unwrap();
        // The active strategy is still the last registered one.
        assert_eq!(domain.strategies().len(), 1);
    }
}
