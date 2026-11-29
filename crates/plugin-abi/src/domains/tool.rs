//! `ctx.tool`: the tool editor, transforms, hooks and reload.

use crate::error::Error;
use crate::hooks::TransformDomain;
use crate::registration::Registration;
use crate::tool::{ExecuteAfter, ExecuteBefore, Registry, ToolHooks, ToolInfo, ToolOptions};
use serde_json::Value;
use std::sync::Arc;

/// `ToolEditor` from `effect/tool.ts`.
#[derive(Clone, Debug, Default)]
pub struct ToolEditor {
    pub tools: Vec<ToolInfo>,
    pub namespaces: Vec<Value>,
}

impl ToolEditor {
    pub fn from_registry(registry: &Registry) -> Self {
        Self {
            tools: registry.definitions_v2(),
            namespaces: Vec::new(),
        }
    }

    pub fn list(&self) -> Vec<ToolInfo> {
        self.tools.clone()
    }

    pub fn get(&self, id: &str) -> Option<ToolInfo> {
        self.tools.iter().find(|tool| tool.name == id).cloned()
    }

    pub fn namespace(&mut self, namespace: Value) {
        self.namespaces.push(namespace);
    }

    pub fn add(&mut self, tool: ToolInfo) {
        self.tools.retain(|existing| existing.name != tool.name);
        self.tools.push(tool);
    }

    /// Missing IDs are ignored.
    pub fn update<F>(&mut self, id: &str, update: F)
    where
        F: FnOnce(&mut ToolInfo),
    {
        if let Some(tool) = self.tools.iter_mut().find(|tool| tool.name == id) {
            update(tool);
        }
    }

    pub fn remove(&mut self, id: &str) -> Option<ToolInfo> {
        let position = self.tools.iter().position(|tool| tool.name == id)?;
        Some(self.tools.remove(position))
    }

    /// Set the `namespace` option of a tool, mirroring `Tool.Options`.
    pub fn namespace_tool(&mut self, id: &str, namespace: impl Into<String>) {
        self.update(id, |tool| {
            tool.options.namespace = Some(namespace.into());
        });
    }
}

#[derive(Clone)]
pub struct ToolDomain {
    inner: TransformDomain<ToolEditor>,
    registry: Registry,
    hooks: Arc<ToolHooks>,
    base: Arc<std::sync::RwLock<ToolEditor>>,
}

impl ToolDomain {
    /// Capture the current registry snapshot as the source for transforms.
    pub fn new(registry: Registry) -> Self {
        let hooks = Arc::new(ToolHooks::default());
        let mut registry = registry;
        registry.set_hooks(hooks.clone());
        let base = Arc::new(std::sync::RwLock::new(ToolEditor::from_registry(&registry)));
        let source = base.clone();
        let inner = TransformDomain::with_source(move || {
            source.read().unwrap_or_else(|e| e.into_inner()).clone()
        });
        Self {
            inner,
            registry,
            hooks,
            base,
        }
    }

    /// Add a tool registered outside `setup` (a legacy `Plugin::register`
    /// implementation or `Host::register_tool`) to the transform source.
    pub fn register_external(&self, info: ToolInfo) {
        {
            let mut base = self.base.write().unwrap_or_else(|e| e.into_inner());
            base.tools.retain(|tool| tool.name != info.name);
            base.tools.push(info);
        }
        let _ = self.reload();
    }

    /// Remove an external tool when its plugin is unloaded.
    pub fn remove_external(&self, name: &str) {
        {
            self.base
                .write()
                .unwrap_or_else(|e| e.into_inner())
                .tools
                .retain(|tool| tool.name != name);
        }
        let _ = self.reload();
    }

    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    pub fn transform<F>(&self, callback: F) -> Registration
    where
        F: Fn(&mut ToolEditor) + Send + Sync + 'static,
    {
        let registration = self.inner.transform(callback);
        let _ = self.reload();
        registration
    }

    /// Rerun every transform and publish the resulting tool values to the
    /// registry used by the host.
    pub fn reload(&self) -> Result<(), Error> {
        self.inner.reload()?;
        let tools = self.inner.with_editor(|editor| editor.tools.clone());
        self.registry.replace_infos(tools);
        Ok(())
    }

    pub async fn reload_async(&self) -> Result<(), Error> {
        self.reload()
    }

    pub fn list(&self) -> Vec<ToolInfo> {
        self.inner.with_editor(|editor| editor.list())
    }

    pub fn get(&self, id: &str) -> Option<ToolInfo> {
        self.inner.with_editor(|editor| editor.get(id))
    }

    /// `ctx.tool.hook("execute.before" | "execute.after", callback)`.
    pub fn hook<F>(&self, name: &str, callback: F) -> Result<Registration, Error>
    where
        F: Fn(&ExecuteBefore) -> Result<(), Error> + Send + Sync + 'static,
    {
        match name {
            "execute.before" => Ok(self.hooks.before.add(callback)),
            other => Err(Error::Unsupported(format!("tool hook {other}"))),
        }
    }

    /// The after hook receives a different event type; use this form for it.
    pub fn hook_after<F>(&self, callback: F) -> Registration
    where
        F: Fn(&ExecuteAfter) -> Result<(), Error> + Send + Sync + 'static,
    {
        self.hooks.after.add(callback)
    }

    pub fn hooks(&self) -> Arc<ToolHooks> {
        self.hooks.clone()
    }

    /// Convenience for setting a tool's options from a transform.
    pub fn set_options(&self, id: &str, options: ToolOptions) {
        let id = id.to_owned();
        self.inner.transform(move |editor| {
            editor.update(&id, |tool| tool.options = options.clone());
        });
        let _ = self.reload();
    }

    pub fn generation(&self) -> u64 {
        self.inner.generation()
    }
}

impl std::fmt::Debug for ToolDomain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ToolDomain")
            .field("tools", &self.list().len())
            .field("generation", &self.generation())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registration::block_on;
    use crate::tool::ToolContext;
    use serde_json::json;

    #[test]
    fn editor_add_update_remove_and_reload() {
        let registry = Registry::new();
        let domain = ToolDomain::new(registry.clone());
        let registration = domain.transform(|editor| {
            editor.add(ToolInfo::new("greet", "greet", json!({"type": "object"}), |_, _| {
                Ok(crate::tool::ToolResult::text("hi"))
            }).output(json!({"type": "string"})));
        });
        assert_eq!(domain.list().len(), 1);
        assert_eq!(domain.get("greet").unwrap().output, Some(json!({"type": "string"})));
        assert_eq!(registry.names(), Vec::<String>::new());
        let result = block_on(registry.execute_with_context("greet", json!({}), ToolContext::default())).unwrap();
        assert_eq!(result.into_text(), "hi");
        registration.dispose_blocking().unwrap();
        domain.reload().unwrap();
        assert!(domain.list().is_empty());
    }
}
