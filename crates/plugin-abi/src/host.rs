//! Port of `packages/plugin/src/effect/registration.ts` (native Rust host).
//!
//! `load`, `ids`, `register_tool` and `registry` keep their old signatures.
//! Setup, async cleanup, reload and unload are additive.

use crate::context::Context;
use crate::domains::PluginInfo;
use crate::error::Error;
use crate::plugin::Plugin;
use crate::registration::{block_on, Cleanup, Registration};
use crate::runtime::{Module, ModuleRegistry, RuntimeInfo};
use crate::tool::{Registry, Tool};
use std::collections::BTreeSet;
use std::sync::Arc;

/// One loaded plugin plus everything its setup created.
pub struct Activation {
    pub id: String,
    pub name: String,
    plugin: Box<dyn Plugin>,
    cleanup: Cleanup,
    registrations: Vec<Registration>,
    tools: Vec<String>,
}

impl std::fmt::Debug for Activation {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Activation")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("tools", &self.tools)
            .field("registrations", &self.registrations.len())
            .finish()
    }
}

pub struct Host {
    activations: Vec<Activation>,
    registry: Registry,
    context: Context,
    modules: ModuleRegistry,
    external_plugins: Vec<PluginInfo>,
}

impl Host {
    pub fn new() -> Self {
        let registry = Registry::new();
        Self {
            activations: Vec::new(),
            context: Context::with_registry("host", serde_json::json!({}), registry.clone()),
            registry,
            modules: ModuleRegistry::new(),
            external_plugins: Vec::new(),
        }
    }

    /// Legacy sync loading. Use `try_load`/`load_async` to observe errors.
    pub fn load(&mut self, plugin: Box<dyn Plugin>) {
        if let Err(error) = block_on(self.load_async(plugin)) {
            eprintln!("plugin load failed: {error}");
        }
    }

    pub fn try_load<P: Into<Box<dyn Plugin>>>(&mut self, plugin: P) -> Result<(), Error> {
        block_on(self.load_async(plugin))
    }

    /// Load a plugin, run its async setup and publish tool transforms.
    pub async fn load_async<P: Into<Box<dyn Plugin>>>(&mut self, plugin: P) -> Result<(), Error> {
        let plugin: Box<dyn Plugin> = plugin.into();
        let id = plugin.id().to_owned();
        let name = plugin.name().to_owned();
        let registration_id = Registration::next_id();
        let before: BTreeSet<String> = self
            .registry
            .definitions_v2()
            .into_iter()
            .map(|info| info.name)
            .collect();

        {
            let mut registry = self.registry.clone();
            plugin.register(&mut registry);
        }
        for info in self.registry.definitions_v2() {
            if !before.contains(&info.name) {
                self.context.tool.register_external(info);
            }
        }
        let cleanup = plugin.setup(&mut self.context).await?;
        self.context.tool.reload()?;
        let after: BTreeSet<String> = self
            .registry
            .definitions_v2()
            .into_iter()
            .map(|info| info.name)
            .collect();
        let tools: Vec<String> = after.difference(&before).cloned().collect();
        let registrations = Registration::live_since(registration_id);
        self.activations.push(Activation {
            id: id.clone(),
            name,
            plugin,
            cleanup,
            registrations,
            tools,
        });
        self.sync_plugin_list();
        Ok(())
    }

    /// Plugin ids in load order; not tool names (PL22).
    pub fn ids(&self) -> Vec<&str> {
        self.activations.iter().map(|activation| activation.id.as_str()).collect()
    }

    /// `plugin.list` entries with identity and tool names.
    pub fn list(&self) -> Vec<PluginInfo> {
        let mut entries: Vec<PluginInfo> = self
            .activations
            .iter()
            .map(|activation| PluginInfo {
                id: activation.id.clone(),
                name: activation.name.clone(),
                tools: activation.tools.clone(),
                version: self
                    .modules
                    .get(&activation.id)
                    .map(|module| module.version),
            })
            .collect();
        let known: Vec<String> = entries.iter().map(|entry| entry.id.clone()).collect();
        entries.extend(
            self.external_plugins
                .iter()
                .filter(|entry| !known.contains(&entry.id))
                .cloned(),
        );
        entries
    }

    /// Plugins loaded outside `Host::load` (native cdylibs discovered by the
    /// loader) still appear in `plugin.list` with their identity.
    pub fn set_external_plugins(&mut self, entries: Vec<PluginInfo>) {
        self.external_plugins = entries;
        self.sync_plugin_list();
    }

    pub fn activations(&self) -> &[Activation] {
        &self.activations
    }

    pub fn register_tool(&mut self, tool: Arc<dyn Tool>) {
        let name = tool.name().to_owned();
        self.registry.register(tool);
        if let Some(info) = self.registry.get_info(&name) {
            self.context.tool.register_external(info);
        }
    }

    pub fn registry(&self) -> Registry {
        self.registry.clone()
    }

    pub fn context(&self) -> &Context {
        &self.context
    }

    pub fn context_mut(&mut self) -> &mut Context {
        &mut self.context
    }

    pub fn modules(&self) -> &ModuleRegistry {
        &self.modules
    }

    /// Register versioned module identity; an incompatible major is refused.
    pub fn register_module(&self, module: Module) -> Result<(), Error> {
        self.modules.register(module)
    }

    pub fn runtime(&self) -> RuntimeInfo {
        RuntimeInfo::current()
    }

    fn sync_plugin_list(&mut self) {
        self.context.with_plugin_infos(self.list());
    }

    /// Dispose everything a setup created, then remove its plugin tools.
    pub async fn unload(&mut self, id: &str) -> Result<(), Error> {
        let position = self
            .activations
            .iter()
            .position(|activation| activation.id == id)
            .ok_or_else(|| Error::NotFound(format!("plugin {id}")))?;
        let activation = self.activations.remove(position);
        for registration in &activation.registrations {
            registration.dispose().await?;
        }
        activation.cleanup.call().await?;
        for tool in &activation.tools {
            self.registry.remove(tool);
            self.context.tool.remove_external(tool);
        }
        self.modules.remove(id);
        self.context.tool.reload()?;
        self.sync_plugin_list();
        Ok(())
    }

    pub fn unload_blocking(&mut self, id: &str) -> Result<(), Error> {
        block_on(self.unload(id))
    }

    /// Replace a plugin: dispose the old generation before setting up the new
    /// one, like a TS hot reload.
    pub async fn reload(&mut self, id: &str) -> Result<(), Error> {
        let position = self
            .activations
            .iter()
            .position(|activation| activation.id == id)
            .ok_or_else(|| Error::NotFound(format!("plugin {id}")))?;
        let activation = self.activations.remove(position);
        for registration in &activation.registrations {
            registration.dispose().await?;
        }
        activation.cleanup.call().await?;
        for tool in &activation.tools {
            self.registry.remove(tool);
            self.context.tool.remove_external(tool);
        }
        self.load_async(activation.plugin).await
    }

    pub fn reload_blocking(&mut self, id: &str) -> Result<(), Error> {
        block_on(self.reload(id))
    }

    pub fn unload_all(&mut self) -> Result<(), Error> {
        let ids: Vec<String> = self.ids().into_iter().map(str::to_owned).collect();
        for id in ids {
            self.unload_blocking(&id)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin::{define, Definition};
    use serde_json::json;
    use std::sync::atomic::Ordering;

    #[test]
    fn load_ids_are_plugin_ids_and_unload_runs_cleanup() {
        let cleanup_calls = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let calls = cleanup_calls.clone();
        let mut host = Host::new();
        host.try_load(define(Definition::with_cleanup("example", move |ctx| {
            ctx.storage.set("id", json!("example")).unwrap();
            let calls = calls.clone();
            Ok(Cleanup::from(move || {
                let calls = calls.clone();
                async move {
                    calls.fetch_add(1, Ordering::Relaxed);
                    Ok(())
                }
            }))
        })))
        .unwrap();
        assert_eq!(host.ids(), vec!["example"]);
        assert_eq!(host.list()[0].name, "example");
        assert_eq!(host.context().storage.get("id"), Some(json!("example")));
        host.unload_blocking("example").unwrap();
        assert_eq!(cleanup_calls.load(Ordering::Relaxed), 1);
        assert!(host.ids().is_empty());
    }

    #[test]
    fn reload_disposes_old_registrations_before_setup() {
        let mut host = Host::new();
        let plugin = || {
            define(Definition::sync("reloader", |ctx| {
                ctx.event.subscribe(&["session.updated"]);
                Ok(())
            }))
        };
        host.try_load(plugin()).unwrap();
        assert_eq!(host.context().event.subscriber_count(), 1);
        host.reload_blocking("reloader").unwrap();
        assert_eq!(host.context().event.subscriber_count(), 1);
        host.unload_blocking("reloader").unwrap();
        assert_eq!(host.context().event.subscriber_count(), 0);
    }
}
