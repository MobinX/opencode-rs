//! Port of `packages/plugin/src/effect/registration.ts` (native Rust host).

use crate::plugin::Plugin;
use crate::tool::{Registry, Tool};
use std::sync::Arc;

#[derive(Default)]
pub struct Host {
    plugins: Vec<Box<dyn Plugin>>,
    registry: Registry,
}

impl Host {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn load(&mut self, plugin: Box<dyn Plugin>) {
        plugin.register(&mut self.registry);
        self.plugins.push(plugin);
    }

    pub fn ids(&self) -> Vec<&str> {
        self.plugins.iter().map(|plugin| plugin.id()).collect()
    }

    pub fn register_tool(&mut self, tool: Arc<dyn Tool>) {
        self.registry.register(tool);
    }

    pub fn registry(&self) -> Registry {
        self.registry.clone()
    }
}
