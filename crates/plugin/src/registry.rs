//! Port of `packages/plugin/src/effect/registration.ts` (`load`).

use crate::builtin::{figma::Figma, gui::Gui, latex::Latex, mermaid::Mermaid};
use crate::native;
use opencode_plugin_abi::Host;
use std::path::PathBuf;

/// Load all built-in Rust plugins into a host. No JS runtime and no Luau VM.
pub fn load_builtins() -> Host {
    let mut host = Host::new();
    host.load(Box::new(Latex));
    host.load(Box::new(Mermaid));
    host.load(Box::new(Figma));
    host.load(Box::new(Gui));

    // Native cdylib plugins: OPENCODE_PLUGIN_DIR or the config directory.
    let dir = std::env::var_os("OPENCODE_PLUGIN_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| opencode_util::paths::config_dir().join("plugin"));
    for tool in native::load_dir(&dir) {
        host.register_tool(tool);
    }
    host
}
