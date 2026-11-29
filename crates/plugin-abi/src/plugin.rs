//! `Plugin.define({ id, setup(ctx) })` for Rust.
//!
//! The legacy `Plugin` trait (`id`, `name`, `register`) is unchanged for
//! built-ins; new methods have defaults so existing implementations compile.

use crate::context::Context;
use crate::error::Error;
use crate::registration::{BoxFuture, Cleanup};
use crate::tool::Registry;
use async_trait::async_trait;
use std::sync::Arc;

pub type SetupFuture<'a> = BoxFuture<'a, Result<Cleanup, Error>>;

/// `setup: (ctx) => Promise<Cleanup | void>` with a lifetime that lets the
/// setup body use the context while its future is polled.
pub type SetupFn = Arc<dyn for<'a> Fn(&'a mut Context) -> SetupFuture<'a> + Send + Sync>;

/// The TS definition object: `id` plus `setup`. `name` is optional (PL29).
#[derive(Clone)]
pub struct Definition {
    pub id: String,
    pub setup: SetupFn,
}

impl Definition {
    pub fn new<F>(id: impl Into<String>, setup: F) -> Self
    where
        F: for<'a> Fn(&'a mut Context) -> SetupFuture<'a> + Send + Sync + 'static,
    {
        Self {
            id: id.into(),
            setup: Arc::new(setup),
        }
    }

    /// A synchronous setup body, for plugins that only register hooks.
    pub fn sync<F>(id: impl Into<String>, setup: F) -> Self
    where
        F: Fn(&mut Context) -> Result<(), Error> + Send + Sync + 'static,
    {
        Self::new(id, move |ctx| {
            let result = setup(ctx);
            Box::pin(async move {
                result?;
                Ok(Cleanup::none())
            })
        })
    }

    /// A synchronous setup body that also returns a cleanup function.
    pub fn with_cleanup<F>(id: impl Into<String>, setup: F) -> Self
    where
        F: Fn(&mut Context) -> Result<Cleanup, Error> + Send + Sync + 'static,
    {
        Self::new(id, move |ctx| {
            let result = setup(ctx);
            Box::pin(async move { result })
        })
    }
}

impl std::fmt::Debug for Definition {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Definition").field("id", &self.id).finish_non_exhaustive()
    }
}

/// A plugin created by [`define`]. It implements the legacy `Plugin` trait so
/// `Host::load` keeps working unchanged.
pub struct DefinedPlugin {
    id: String,
    setup: SetupFn,
}

impl DefinedPlugin {
    pub fn new(definition: Definition) -> Self {
        Self {
            id: definition.id,
            setup: definition.setup,
        }
    }

    pub fn id(&self) -> &str {
        &self.id
    }
}

impl From<Definition> for DefinedPlugin {
    fn from(definition: Definition) -> Self {
        Self::new(definition)
    }
}

impl From<DefinedPlugin> for Box<dyn Plugin> {
    fn from(plugin: DefinedPlugin) -> Self {
        Box::new(plugin)
    }
}

impl From<Definition> for Box<dyn Plugin> {
    fn from(definition: Definition) -> Self {
        Box::new(DefinedPlugin::new(definition))
    }
}

impl std::fmt::Debug for DefinedPlugin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DefinedPlugin").field("id", &self.id).finish()
    }
}

#[async_trait]
impl Plugin for DefinedPlugin {
    fn id(&self) -> &str {
        &self.id
    }

    async fn setup(&self, context: &mut Context) -> Result<Cleanup, Error> {
        (self.setup)(context).await
    }
}

#[async_trait]
pub trait Plugin: Send + Sync {
    /// Stable plugin identity, e.g. `opencode.tool.read`.
    fn id(&self) -> &str;

    /// Legacy display name; defaults to `id` so TS plugins need only `id`.
    fn name(&self) -> &str {
        self.id()
    }

    /// Legacy tool registration. Defined plugins register through `setup`.
    fn register(&self, _registry: &mut Registry) {}

    /// Async setup. The returned cleanup runs on unload/replace.
    async fn setup(&self, _context: &mut Context) -> Result<Cleanup, Error> {
        Ok(Cleanup::none())
    }
}

/// `Plugin.define({ id, setup })`.
pub fn define<D>(definition: D) -> DefinedPlugin
where
    D: Into<Definition>,
{
    DefinedPlugin::from(definition.into())
}

impl dyn Plugin {
    /// Namespace-style call: `Plugin::define(...)`.
    pub fn define<D>(definition: D) -> DefinedPlugin
    where
        D: Into<Definition>,
    {
        define(definition)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registration::block_on;
    use serde_json::json;

    #[test]
    fn define_runs_async_setup_and_returns_cleanup() {
        let plugin = define(Definition::new("example", |ctx: &mut Context| {
            Box::pin(async move {
                ctx.options.set("seen", json!(true));
                Ok(Cleanup::from(|| async { Ok(()) }))
            })
        }));
        assert_eq!(plugin.id(), "example");
        let mut context = Context::new("example", json!({}));
        let cleanup = block_on(plugin.setup(&mut context)).unwrap();
        assert_eq!(context.options.bool("seen"), Some(true));
        cleanup.call_blocking().unwrap();
    }

    #[test]
    fn naive_setup_is_supported() {
        // `<dyn Plugin>::define` is the namespace form of `Plugin.define`.
        let plugin = <dyn Plugin>::define(Definition::sync("plain", |ctx| {
            ctx.event.subscribe(&["session.updated"]);
            Ok(())
        }));
        let mut context = Context::new("plain", json!({}));
        block_on(plugin.setup(&mut context)).unwrap();
        assert_eq!(context.event.subscriber_count(), 1);
    }
}
