//! Port of `packages/plugin/src/effect/plugin.ts` (`Plugin`).

use crate::tool::Registry;

pub trait Plugin: Send + Sync {
    /// `id` from the TS plugin definition, e.g. `opencode.tool.read`.
    fn id(&self) -> &str;
    fn name(&self) -> &str;
    /// Register this plugin's tools into the host registry.
    fn register(&self, registry: &mut Registry);
}
