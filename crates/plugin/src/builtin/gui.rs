//! Rust port of the built-in `gui-plugins` surface.
use async_trait::async_trait;
use opencode_plugin_abi::{Error, Plugin, Registry, Tool};
use serde_json::{json, Value};

pub struct Gui;

#[async_trait]
impl Tool for Gui {
    fn name(&self) -> &str { "gui_render" }
    fn description(&self) -> String { "Render a lightweight native UI description.".to_owned() }
    fn input(&self) -> Value {
        json!({ "type": "object", "properties": { "tree": { "type": "string" } }, "required": ["tree"] })
    }
    async fn execute(&self, args: Value) -> Result<String, Error> {
        let tree = args.get("tree").and_then(Value::as_str).unwrap_or_default();
        Ok(json!({ "rendered": true, "nodes": tree.lines().count() }).to_string())
    }
}

impl Plugin for Gui {
    fn id(&self) -> &str { "opencode.plugin.gui" }
    fn name(&self) -> &str { "gui-plugins" }
    fn register(&self, registry: &mut Registry) {
        registry.register(std::sync::Arc::new(Gui));
    }
}
