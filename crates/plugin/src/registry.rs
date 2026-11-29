//! Port of `packages/plugin/src/effect/registration.ts` (`load`).

use crate::builtin::{figma::Figma, gui::Gui, latex::Latex, mermaid::Mermaid};
use crate::native;
use opencode_plugin_abi::runtime::{Module, RuntimeInfo};
use opencode_plugin_abi::{Host, PluginInfo};
use std::path::PathBuf;

/// Load all built-in Rust plugins into a host. No JS runtime and no Luau VM.
pub fn load_builtins() -> Host {
    let mut host = Host::new();
    host.load(Box::new(Latex));
    host.load(Box::new(Mermaid));
    host.load(Box::new(Figma));
    host.load(Box::new(Gui));

    // Native cdylib plugins: OPENCODE_PLUGIN_DIR or the config directory.
    // A plugin directory's manifest (plugin.json/package.json) supplies its id.
    let dir = std::env::var_os("OPENCODE_PLUGIN_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| opencode_util::paths::config_dir().join("plugin"));
    let mut external = Vec::new();
    for (manifest, tools) in native::load_dir_with_manifests(&dir) {
        for tool in tools {
            host.register_tool(tool);
        }
        let module = Module {
            id: manifest.id.clone(),
            name: manifest.name.clone(),
            version: manifest
                .options
                .get("version")
                .and_then(|value| value.as_str())
                .unwrap_or("0.1.0")
                .to_owned(),
            runtime: RuntimeInfo::current(),
            manifest: manifest.clone(),
        };
        if host.register_module(module).is_ok() {
            external.push(PluginInfo {
                id: manifest.id.clone(),
                name: manifest.name.clone(),
                tools: manifest.entrypoints.keys().cloned().collect(),
                version: manifest.options.get("version").and_then(|value| value.as_str()).map(str::to_owned),
            });
        }
    }
    host.set_external_plugins(external);
    host
}

/// Load only the built-in plugins, without scanning the native plugin dir.
pub fn load_builtins_only() -> Host {
    let mut host = Host::new();
    host.load(Box::new(Latex));
    host.load(Box::new(Mermaid));
    host.load(Box::new(Figma));
    host.load(Box::new(Gui));
    host
}
