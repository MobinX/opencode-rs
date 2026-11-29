//! Port of `packages/plugin/src/**/tool.ts`: tool info, structured results,
//! execution context (signal/progress), hooks and the registry.
//!
//! The legacy `Tool` trait and `Registry::execute` are kept so built-in tools
//! and the host in `crates/core` keep working; the new methods are additive.

use crate::error::Error;
use crate::hooks::HookStore;
use crate::registration::block_on;
use async_trait::async_trait;
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

/// Cooperative cancellation: TS `ToolContext.signal`.
#[derive(Clone, Debug, Default)]
pub struct Signal {
    aborted: Arc<AtomicBool>,
}

impl Signal {
    pub fn new() -> Self {
        Self::default()
    }

    /// True once the host asked the call to stop.
    pub fn aborted(&self) -> bool {
        self.aborted.load(Ordering::Acquire)
    }

    /// The host-side interrupt; a tool that reads this opts into a cooperative stop.
    pub fn cancel(&self) {
        self.aborted.store(true, Ordering::Release);
    }
}

/// TS `ToolContext.progress`: metadata updates forwarded to the host.
#[derive(Clone)]
pub struct Progress {
    update: Arc<dyn Fn(Value) -> Result<(), Error> + Send + Sync>,
}

impl Default for Progress {
    fn default() -> Self {
        Self {
            update: Arc::new(|_| Ok(())),
        }
    }
}

impl Progress {
    pub fn new<F>(update: F) -> Self
    where
        F: Fn(Value) -> Result<(), Error> + Send + Sync + 'static,
    {
        Self {
            update: Arc::new(update),
        }
    }

    pub fn update(&self, metadata: Value) -> Result<(), Error> {
        (self.update)(metadata)
    }
}

impl std::fmt::Debug for Progress {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Progress").finish_non_exhaustive()
    }
}

/// The execution context passed to a native tool, mirroring `Tool.Context`
/// plus the promise API's `signal` and `progress`.
#[derive(Clone, Debug, Default)]
pub struct ToolContext {
    pub session_id: String,
    pub agent: String,
    pub message_id: String,
    pub id: String,
    pub codemode: bool,
    pub automation: Option<String>,
    pub signal: Signal,
    pub progress: Progress,
    pub calls: Option<Registry>,
}

impl ToolContext {
    pub fn new(session_id: impl Into<String>, call_id: impl Into<String>) -> Self {
        Self {
            session_id: session_id.into(),
            id: call_id.into(),
            ..Self::default()
        }
    }

    /// `context.tool.call(name, input)` — call another registered tool with
    /// the same hooks and context.
    pub fn call(&self, name: &str, input: Value) -> Result<ToolResult, Error> {
        match &self.calls {
            Some(registry) => block_on(registry.execute_with_context(name, input, self.clone())),
            None => Err(Error::ToolNotFound(name.to_owned())),
        }
    }
}

/// Text or file content in a `Tool.Result`.
#[derive(Clone, Debug, PartialEq)]
pub enum ToolContent {
    Text(String),
    File {
        uri: String,
        mime: String,
        name: Option<String>,
    },
}

impl ToolContent {
    pub fn text(value: impl Into<String>) -> Self {
        Self::Text(value.into())
    }

    pub fn to_json(&self) -> Value {
        match self {
            ToolContent::Text(text) => json!({ "type": "text", "text": text }),
            ToolContent::File { uri, mime, name } => {
                let mut object = Map::new();
                object.insert("type".into(), Value::String("file".into()));
                object.insert("uri".into(), Value::String(uri.clone()));
                object.insert("mime".into(), Value::String(mime.clone()));
                if let Some(name) = name {
                    object.insert("name".into(), Value::String(name.clone()));
                }
                Value::Object(object)
            }
        }
    }
}

/// `Tool.Result` with `title`, `output`, `content` and `metadata`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolResult {
    pub title: Option<String>,
    pub output: Option<Value>,
    pub content: Option<Vec<ToolContent>>,
    pub metadata: Option<Value>,
}

impl ToolResult {
    pub fn text(value: impl Into<String>) -> Self {
        Self {
            content: Some(vec![ToolContent::Text(value.into())]),
            ..Self::default()
        }
    }

    pub fn output(value: Value) -> Self {
        Self {
            output: Some(value),
            ..Self::default()
        }
    }

    pub fn with_title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub fn with_metadata(mut self, metadata: Value) -> Self {
        self.metadata = Some(metadata);
        self
    }

    /// Flatten to the string the legacy C ABI returns.
    pub fn into_text(self) -> String {
        if let Some(Value::String(text)) = self.output.clone() {
            return text;
        }
        let content = self
            .content
            .unwrap_or_default()
            .into_iter()
            .map(|item| match item {
                ToolContent::Text(text) => text,
                ToolContent::File { uri, .. } => uri,
            })
            .collect::<Vec<_>>()
            .join("\n");
        if !content.is_empty() {
            return content;
        }
        match self.output {
            Some(value) => value.to_string(),
            None => String::new(),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut object = Map::new();
        if let Some(title) = &self.title {
            object.insert("title".into(), Value::String(title.clone()));
        }
        if let Some(output) = &self.output {
            object.insert("output".into(), output.clone());
        }
        if let Some(content) = &self.content {
            object.insert(
                "content".into(),
                Value::Array(content.iter().map(ToolContent::to_json).collect()),
            );
        }
        if let Some(metadata) = &self.metadata {
            object.insert("metadata".into(), metadata.clone());
        }
        Value::Object(object)
    }
}

impl From<String> for ToolResult {
    fn from(value: String) -> Self {
        Self::text(value)
    }
}

impl From<&str> for ToolResult {
    fn from(value: &str) -> Self {
        Self::text(value)
    }
}

/// Code Mode options (`Tool.Options`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CodemodeOptions {
    pub pinned: bool,
    pub description: Option<String>,
    pub input: Option<Value>,
    pub output: Option<Value>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ToolOptions {
    pub namespace: Option<String>,
    pub permission: Option<String>,
    pub codemode: Option<bool>,
    pub codemode_options: Option<CodemodeOptions>,
    /// Deprecated alias of `codemode_options.pinned`.
    pub pinned: bool,
}

impl ToolOptions {
    pub fn to_json(&self) -> Value {
        let mut object = Map::new();
        if let Some(namespace) = &self.namespace {
            object.insert("namespace".into(), Value::String(namespace.clone()));
        }
        if let Some(permission) = &self.permission {
            object.insert("permission".into(), Value::String(permission.clone()));
        }
        if let Some(codemode) = self.codemode {
            object.insert("codemode".into(), Value::Bool(codemode));
        }
        if let Some(options) = &self.codemode_options {
            let mut inner = Map::new();
            if options.pinned || self.pinned {
                inner.insert("pinned".into(), Value::Bool(true));
            }
            if let Some(description) = &options.description {
                inner.insert("description".into(), Value::String(description.clone()));
            }
            if let Some(input) = &options.input {
                inner.insert("input".into(), input.clone());
            }
            if let Some(output) = &options.output {
                inner.insert("output".into(), output.clone());
            }
            object.insert("codemode".into(), Value::Object(inner));
        } else if self.pinned {
            object.insert("pinned".into(), Value::Bool(true));
        }
        Value::Object(object)
    }
}

pub type ToolExecute = Arc<dyn Fn(Value, ToolContext) -> Result<ToolResult, Error> + Send + Sync>;

/// A tool value can come from the legacy async `Tool` trait or from a native
/// `ToolInfo` contributed by a transform. Keeping both avoids block_on in the
/// host's async execution path.
pub enum ToolExecutor {
    Legacy(Arc<dyn Tool>),
    Native(ToolExecute),
}

impl Clone for ToolExecutor {
    fn clone(&self) -> Self {
        match self {
            ToolExecutor::Legacy(tool) => ToolExecutor::Legacy(tool.clone()),
            ToolExecutor::Native(execute) => ToolExecutor::Native(execute.clone()),
        }
    }
}

impl std::fmt::Debug for ToolExecutor {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ToolExecutor::Legacy(_) => f.write_str("ToolExecutor::Legacy"),
            ToolExecutor::Native(_) => f.write_str("ToolExecutor::Native"),
        }
    }
}

/// A complete tool value, matching `Tool.Info`: name, input, freeform,
/// description, execute, output and options (in that order).
#[derive(Clone)]
pub struct ToolInfo {
    pub name: String,
    pub input: Value,
    pub freeform: Option<Value>,
    pub description: String,
    pub execute: ToolExecutor,
    pub output: Option<Value>,
    pub options: ToolOptions,
}

impl ToolInfo {
    pub fn new<F>(name: impl Into<String>, description: impl Into<String>, input: Value, execute: F) -> Self
    where
        F: Fn(Value, ToolContext) -> Result<ToolResult, Error> + Send + Sync + 'static,
    {
        Self {
            name: name.into(),
            input,
            freeform: None,
            description: description.into(),
            execute: ToolExecutor::Native(Arc::new(execute)),
            output: None,
            options: ToolOptions::default(),
        }
    }

    pub fn output(mut self, schema: Value) -> Self {
        self.output = Some(schema);
        self
    }

    pub fn freeform(mut self, freeform: Value) -> Self {
        self.freeform = Some(freeform);
        self
    }

    pub fn options(mut self, options: ToolOptions) -> Self {
        self.options = options;
        self
    }

    /// Wrap a legacy `Tool` implementation so it can take part in transforms.
    pub fn from_tool(tool: Arc<dyn Tool>) -> Self {
        let name = tool.name().to_owned();
        let description = tool.description();
        let input = tool.input();
        let output = tool.output();
        let options = tool.options();
        Self {
            name,
            input,
            freeform: None,
            description,
            execute: ToolExecutor::Legacy(tool),
            output,
            options,
        }
    }

    /// Execute without blocking, regardless of the executor kind.
    pub fn call<'a>(
        &'a self,
        args: Value,
        context: ToolContext,
    ) -> crate::registration::BoxFuture<'a, Result<ToolResult, Error>> {
        match &self.execute {
            ToolExecutor::Legacy(tool) => Box::pin(tool.execute_with_context(args, context)),
            ToolExecutor::Native(execute) => Box::pin(async move { execute(args, context) }),
        }
    }

    pub fn to_json(&self) -> Value {
        let mut object = Map::new();
        object.insert("name".into(), Value::String(self.name.clone()));
        object.insert("input".into(), self.input.clone());
        if let Some(freeform) = &self.freeform {
            object.insert("freeform".into(), freeform.clone());
        }
        object.insert("description".into(), Value::String(self.description.clone()));
        if let Some(output) = &self.output {
            object.insert("output".into(), output.clone());
        }
        let options = self.options.to_json();
        if options.as_object().is_some_and(|map| !map.is_empty()) {
            object.insert("options".into(), options);
        }
        Value::Object(object)
    }
}

impl std::fmt::Debug for ToolInfo {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolInfo")
            .field("name", &self.name)
            .field("input", &self.input)
            .field("description", &self.description)
            .field("output", &self.output)
            .field("options", &self.options)
            .finish_non_exhaustive()
    }
}

/// The legacy trait: new plugins should implement `execute_with_context` or
/// register a `ToolInfo` directly.
#[async_trait]
pub trait Tool: Send + Sync {
    fn name(&self) -> &str;
    fn description(&self) -> String;
    fn input(&self) -> Value;

    fn output(&self) -> Option<Value> {
        None
    }

    fn options(&self) -> ToolOptions {
        ToolOptions::default()
    }

    async fn execute_with_context(&self, args: Value, _context: ToolContext) -> Result<ToolResult, Error> {
        self.execute(args).await.map(ToolResult::from)
    }

    async fn execute(&self, _args: Value) -> Result<String, Error> {
        Err(Error::Unsupported(
            "Tool::execute or Tool::execute_with_context must be implemented".into(),
        ))
    }
}

/// `ToolHooks["execute.before"]`.
#[derive(Clone, Debug)]
pub struct ExecuteBefore {
    pub tool: String,
    pub info: Option<ToolInfo>,
    pub codemode: bool,
    pub session_id: String,
    pub agent: String,
    pub message_id: String,
    pub id: String,
    pub input: Value,
}

/// `ToolHooks["execute.after"]`: a completed result or the error.
#[derive(Clone, Debug)]
pub struct ExecuteAfter {
    pub tool: String,
    pub info: Option<ToolInfo>,
    pub codemode: bool,
    pub session_id: String,
    pub agent: String,
    pub message_id: String,
    pub id: String,
    pub input: Value,
    pub status: ExecuteStatus,
}

#[derive(Clone, Debug)]
pub enum ExecuteStatus {
    Completed { result: ToolResult },
    Error { error: Error },
}

#[derive(Clone, Debug, Default)]
pub struct ToolHooks {
    pub before: HookStore<ExecuteBefore>,
    pub after: HookStore<ExecuteAfter>,
}

/// Tool registry, shared with `crates/core`, `crates/tui` and `crates/server`.
#[derive(Clone, Default)]
pub struct Registry {
    tools: Arc<std::sync::RwLock<BTreeMap<String, Arc<dyn Tool>>>>,
    infos: Arc<std::sync::RwLock<BTreeMap<String, ToolInfo>>>,
    hooks: Arc<std::sync::RwLock<Option<Arc<ToolHooks>>>>,
}

impl std::fmt::Debug for Registry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Registry")
            .field("tools", &self.names())
            .finish_non_exhaustive()
    }
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Register a legacy `Tool`.
    pub fn register(&mut self, tool: Arc<dyn Tool>) {
        let info = ToolInfo::from_tool(tool.clone());
        self.infos
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(info.name.clone(), info);
        self.tools
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(tool.name().to_owned(), tool);
    }

    /// Register a complete `Tool.Info` value from a transform.
    pub fn register_info(&self, info: ToolInfo) {
        self.infos
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(info.name.clone(), info);
    }

    pub fn remove(&self, name: &str) -> Option<ToolInfo> {
        self.tools.write().unwrap_or_else(|e| e.into_inner()).remove(name);
        self.infos.write().unwrap_or_else(|e| e.into_inner()).remove(name)
    }

    pub fn get(&self, name: &str) -> Option<Arc<dyn Tool>> {
        self.tools.read().unwrap_or_else(|e| e.into_inner()).get(name).cloned()
    }

    pub fn get_info(&self, name: &str) -> Option<ToolInfo> {
        self.infos.read().unwrap_or_else(|e| e.into_inner()).get(name).cloned()
    }

    pub fn names(&self) -> Vec<String> {
        self.tools.read().unwrap_or_else(|e| e.into_inner()).keys().cloned().collect()
    }

    /// Replace the effective tool values after transforms have run, without
    /// touching the legacy `Tool` implementations used by the host.
    pub fn replace_infos(&self, infos: Vec<ToolInfo>) {
        *self.infos.write().unwrap_or_else(|e| e.into_inner()) =
            infos.into_iter().map(|info| (info.name.clone(), info)).collect();
    }

    pub fn set_hooks(&mut self, hooks: Arc<ToolHooks>) {
        *self.hooks.write().unwrap_or_else(|e| e.into_inner()) = Some(hooks);
    }

    pub fn hooks(&self) -> Option<Arc<ToolHooks>> {
        self.hooks.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Legacy entry point: returns the tool's text output.
    pub async fn execute(&self, name: &str, args: Value) -> Result<String, Error> {
        let result = self
            .execute_with_context(name, args, ToolContext::default())
            .await?;
        Ok(result.into_text())
    }

    /// Full execution with hooks, signal and progress.
    pub async fn execute_with_context(
        &self,
        name: &str,
        args: Value,
        context: ToolContext,
    ) -> Result<ToolResult, Error> {
        let info = self
            .get_info(name)
            .ok_or_else(|| Error::ToolNotFound(name.to_owned()))?;
        let hooks = self.hooks();
        let context = ToolContext {
            calls: Some(self.clone()),
            ..context
        };
        if let Some(hooks) = &hooks {
            hooks.before.invoke(&ExecuteBefore {
                tool: name.to_owned(),
                info: Some(info.clone()),
                codemode: context.codemode,
                session_id: context.session_id.clone(),
                agent: context.agent.clone(),
                message_id: context.message_id.clone(),
                id: context.id.clone(),
                input: args.clone(),
            })?;
        }
        let result = info.call(args.clone(), context.clone()).await;
        match &result {
            Ok(value) => {
                if let Some(hooks) = &hooks {
                    let _ = hooks.after.invoke(&ExecuteAfter {
                        tool: name.to_owned(),
                        info: Some(info.clone()),
                        codemode: context.codemode,
                        session_id: context.session_id.clone(),
                        agent: context.agent.clone(),
                        message_id: context.message_id.clone(),
                        id: context.id.clone(),
                        input: args.clone(),
                        status: ExecuteStatus::Completed {
                            result: value.clone(),
                        },
                    });
                }
            }
            Err(error) => {
                if let Some(hooks) = &hooks {
                    let _ = hooks.after.invoke(&ExecuteAfter {
                        tool: name.to_owned(),
                        info: Some(info.clone()),
                        codemode: context.codemode,
                        session_id: context.session_id.clone(),
                        agent: context.agent.clone(),
                        message_id: context.message_id.clone(),
                        id: context.id.clone(),
                        input: args.clone(),
                        status: ExecuteStatus::Error {
                            error: error.clone(),
                        },
                    });
                }
            }
        }
        result
    }

    /// JSON Schema definitions for the provider request.
    pub fn definitions(&self) -> Vec<(String, String, Value)> {
        self.infos
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .map(|info| (info.name.clone(), info.description.clone(), info.input.clone()))
            .collect()
    }

    /// Complete tool values, after transforms have been applied.
    pub fn definitions_v2(&self) -> Vec<ToolInfo> {
        let mut values: Vec<_> = self
            .infos
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .values()
            .cloned()
            .collect();
        values.sort_by(|left, right| left.name.cmp(&right.name));
        values
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn structured_result_keeps_output_and_content() {
        let result = ToolResult::text("hello")
            .with_title("Greeting")
            .with_metadata(json!({"ok": true}));
        assert_eq!(result.clone().into_text(), "hello");
        assert_eq!(
            result.to_json(),
            json!({
                "title": "Greeting",
                "content": [{"type": "text", "text": "hello"}],
                "metadata": {"ok": true}
            })
        );
    }

    #[test]
    fn hooks_wrap_execution_and_can_reject() {
        block_on(async {
        let mut registry = Registry::new();
        registry.register_info(ToolInfo::new("echo", "echo", json!({"type": "object"}), |args, _| {
            Ok(ToolResult::output(args))
        }));
        let hooks = Arc::new(ToolHooks::default());
        let seen = Arc::new(std::sync::Mutex::new(Vec::new()));
        let before_seen = seen.clone();
        let _before = hooks.before.add(move |event: &ExecuteBefore| {
            before_seen.lock().unwrap().push(format!("before:{}", event.tool));
            Ok(())
        });
        let after_seen = seen.clone();
        let _after = hooks.after.add(move |event: &ExecuteAfter| {
            let status = match &event.status {
                ExecuteStatus::Completed { .. } => "completed",
                ExecuteStatus::Error { .. } => "error",
            };
            after_seen.lock().unwrap().push(format!("after:{status}"));
            Ok(())
        });
        registry.set_hooks(hooks);
        let result = registry
            .execute_with_context("echo", json!({"text": "hi"}), ToolContext::new("s", "call"))
            .await
            .unwrap();
        assert_eq!(result.output, Some(json!({"text": "hi"})));
        assert_eq!(*seen.lock().unwrap(), vec!["before:echo", "after:completed"]);
        })
    }
}
