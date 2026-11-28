//! Port of `packages/plugin/src/effect/tool.ts`: the `Tool` contract and registry.

use async_trait::async_trait;
use serde_json::Value;
use std::collections::BTreeMap;
use std::sync::Arc;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("ToolNotFound: {0}")]
    ToolNotFound(String),
    #[error("ToolFailure: {0}")]
    ToolFailure(String),
}

#[async_trait]
pub trait Tool: Send + Sync {
    fn name(&self) -> &str;
    fn description(&self) -> String;
    fn input(&self) -> Value;
    async fn execute(&self, args: Value) -> Result<String, Error>;
}

#[derive(Clone, Default)]
pub struct Registry {
    tools: Arc<std::sync::RwLock<BTreeMap<String, Arc<dyn Tool>>>>,
}

impl Registry {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn register(&mut self, tool: Arc<dyn Tool>) {
        let mut tools = self.tools.write().expect("tool registry lock poisoned");
        tools.insert(tool.name().to_owned(), tool);
    }

    pub fn get(&self, name: &str) -> Option<Arc<dyn Tool>> {
        self.tools.read().expect("tool registry lock poisoned").get(name).cloned()
    }

    pub fn names(&self) -> Vec<String> {
        self.tools.read().expect("tool registry lock poisoned").keys().cloned().collect()
    }

    pub async fn execute(&self, name: &str, args: Value) -> Result<String, Error> {
        let tool = self.get(name).ok_or_else(|| Error::ToolNotFound(name.to_owned()))?;
        tool.execute(args).await
    }

    /// JSON Schema definitions for the provider request.
    pub fn definitions(&self) -> Vec<(String, String, Value)> {
        self.tools
            .read()
            .expect("tool registry lock poisoned")
            .values()
            .map(|tool| (tool.name().to_owned(), tool.description(), tool.input()))
            .collect()
    }
}
