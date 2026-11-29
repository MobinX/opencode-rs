//! Native TUI contribution surface: slot claims, code-block renderers,
//! components, routes and keymap layers.
//!
//! JSX and reactive rendering (PL17) need a JS host and are intentionally not
//! reproduced; the registration data, ordering and disposer semantics are.

use crate::domains::transform::CommandOutcome;
use crate::error::Error;
use crate::registration::Registration;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// Where a claim sits relative to a slot path, in the TS ordering.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum SlotKind {
    Before = 0,
    #[default]
    Prepend = 1,
    Append = 2,
    After = 3,
    Replace = 4,
}

impl SlotKind {
    pub fn as_str(self) -> &'static str {
        match self {
            SlotKind::Before => "before",
            SlotKind::Prepend => "prepend",
            SlotKind::Append => "append",
            SlotKind::After => "after",
            SlotKind::Replace => "replace",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "before" => Some(Self::Before),
            "prepend" => Some(Self::Prepend),
            "append" => Some(Self::Append),
            "after" => Some(Self::After),
            "replace" => Some(Self::Replace),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placement {
    pub kind: SlotKind,
    pub path: String,
}

impl Placement {
    pub fn new(kind: SlotKind, path: impl Into<String>) -> Self {
        Self {
            kind,
            path: path.into(),
        }
    }

    pub fn before(path: impl Into<String>) -> Self {
        Self::new(SlotKind::Before, path)
    }

    pub fn prepend(path: impl Into<String>) -> Self {
        Self::new(SlotKind::Prepend, path)
    }

    pub fn append(path: impl Into<String>) -> Self {
        Self::new(SlotKind::Append, path)
    }

    pub fn after(path: impl Into<String>) -> Self {
        Self::new(SlotKind::After, path)
    }

    pub fn replace(path: impl Into<String>) -> Self {
        Self::new(SlotKind::Replace, path)
    }
}

/// A native node tree is JSON data; `Keep` and `Hide` mirror the TS render
/// results. Reactivity/JSX is out of scope for the native ABI.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Render {
    #[default]
    Keep,
    Hide,
    Show(Value),
}

pub type SlotRender = Arc<dyn Fn(Value) -> Result<Render, Error> + Send + Sync>;

#[derive(Clone)]
pub struct SlotClaim {
    pub id: u64,
    pub placement: Placement,
    pub render: SlotRender,
    pub enabled: bool,
}

impl SlotClaim {
    pub fn new<F>(id: u64, placement: Placement, render: F) -> Self
    where
        F: Fn(Value) -> Result<Render, Error> + Send + Sync + 'static,
    {
        Self {
            id,
            placement,
            render: Arc::new(render),
            enabled: true,
        }
    }

    pub fn render(&self, input: Value) -> Result<Render, Error> {
        (self.render)(input)
    }
}

impl std::fmt::Debug for SlotClaim {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SlotClaim")
            .field("id", &self.id)
            .field("placement", &self.placement)
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

/// A fenced code block (TS `MarkdownCodeBlockRenderer` input).
#[derive(Clone, Debug, PartialEq)]
pub struct Fence {
    pub key: String,
    pub language: String,
    pub width: u16,
    pub source: String,
}

/// TS `Fenced`: hand the block back, keep the host's rendering, or show lines.
#[derive(Clone, Debug, PartialEq)]
pub enum Fenced {
    Code,
    Keep,
    Lines {
        lines: Vec<Value>,
        fg: Option<String>,
        drag: bool,
    },
}

type FenceRender = Arc<dyn Fn(&Fence) -> Result<Fenced, Error> + Send + Sync>;

#[derive(Clone)]
pub struct Component {
    pub name: String,
    pub render: Arc<dyn Fn(Value) -> Result<Render, Error> + Send + Sync>,
    pub mount: Option<Arc<dyn Fn(Value, bool) -> Result<(), Error> + Send + Sync>>,
}

impl std::fmt::Debug for Component {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Component").field("name", &self.name).finish_non_exhaustive()
    }
}

type RouteRender = Arc<dyn Fn(Value) -> Result<Render, Error> + Send + Sync>;

/// TUI registration state. All registrations are ordered and disposable like
/// their TS counterparts.
#[derive(Clone, Default)]
pub struct TuiDomain {
    next: Arc<AtomicU64>,
    slots: Arc<std::sync::RwLock<Vec<SlotClaim>>>,
    fences: Arc<std::sync::RwLock<BTreeMap<String, FenceRender>>>,
    components: Arc<std::sync::RwLock<BTreeMap<String, Component>>>,
    routes: Arc<std::sync::RwLock<BTreeMap<String, RouteRender>>>,
}

fn is_ancestor(ancestor: &str, path: &str) -> bool {
    path.strip_prefix(ancestor).is_some_and(|rest| rest.starts_with('.'))
}

impl TuiDomain {
    pub fn new() -> Self {
        Self::default()
    }

    /// `ctx.ui.slot(claim)` — claims coexist in plugin registration order.
    pub fn slot(&self, claim: SlotClaim) -> Registration {
        let slots = self.slots.clone();
        let id = claim.id;
        slots.write().unwrap_or_else(|e| e.into_inner()).push(claim);
        Registration::from_fn(move || {
            slots.write().unwrap_or_else(|e| e.into_inner()).retain(|claim| claim.id != id);
            Ok(())
        })
    }

    /// Claim a slot with an inline renderer.
    pub fn claim<F>(&self, placement: Placement, render: F) -> Registration
    where
        F: Fn(Value) -> Result<Render, Error> + Send + Sync + 'static,
    {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.slot(SlotClaim::new(id, placement, render))
    }

    pub fn claims(&self) -> Vec<SlotClaim> {
        self.slots.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Resolve a mounted path. A replacement on the path or the nearest
    /// mounted ancestor takes over; otherwise all additive claims at the path
    /// are returned in registration order.
    pub fn resolve(&self, path: &str) -> Vec<SlotClaim> {
        let claims = self.claims();
        let mut replacers: Vec<&SlotClaim> = claims
            .iter()
            .filter(|claim| {
                claim.enabled
                    && claim.placement.kind == SlotKind::Replace
                    && (claim.placement.path == path || is_ancestor(&claim.placement.path, path))
            })
            .collect();
        replacers.sort_by(|left, right| left.placement.path.len().cmp(&right.placement.path.len()).then(left.id.cmp(&right.id)));
        if let Some(replacement) = replacers.last() {
            return vec![(*replacement).clone()];
        }
        let mut additive: Vec<SlotClaim> = claims
            .into_iter()
            .filter(|claim| claim.enabled && claim.placement.path == path && claim.placement.kind != SlotKind::Replace)
            .collect();
        // `before`, `prepend`, `append`, `after` order, then plugin order.
        additive.sort_by_key(|claim| (claim.placement.kind, claim.id));
        additive
    }

    /// `ctx.markdown.registerCodeBlockRenderer(language, render)`.
    pub fn code_block<F>(&self, language: impl Into<String>, render: F) -> Registration
    where
        F: Fn(&Fence) -> Result<Fenced, Error> + Send + Sync + 'static,
    {
        let language = language.into();
        self.fences
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(language.clone(), Arc::new(render));
        let fences = self.fences.clone();
        Registration::from_fn(move || {
            fences.write().unwrap_or_else(|e| e.into_inner()).remove(&language);
            Ok(())
        })
    }

    pub fn render_code_block(&self, fence: &Fence) -> Option<Fenced> {
        let renderer = self
            .fences
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(&fence.language)
            .cloned()?;
        renderer(fence).ok()
    }

    /// Register a named component with an optional mount/unmount lifetime.
    #[allow(clippy::too_many_arguments)]
    pub fn component<R, M>(&self, name: impl Into<String>, render: R, mount: Option<M>) -> Registration
    where
        R: Fn(Value) -> Result<Render, Error> + Send + Sync + 'static,
        M: Fn(Value, bool) -> Result<(), Error> + Send + Sync + 'static,
    {
        let name = name.into();
        self.components.write().unwrap_or_else(|e| e.into_inner()).insert(
            name.clone(),
            Component {
                name: name.clone(),
                render: Arc::new(render),
                mount: mount.map(|mount| Arc::new(mount) as Arc<dyn Fn(Value, bool) -> Result<(), Error> + Send + Sync>),
            },
        );
        let components = self.components.clone();
        Registration::from_fn(move || {
            components.write().unwrap_or_else(|e| e.into_inner()).remove(&name);
            Ok(())
        })
    }

    pub fn render_component(&self, name: &str, input: Value) -> Result<Render, Error> {
        let component = self
            .components
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(name)
            .cloned()
            .ok_or_else(|| Error::NotFound(format!("component {name}")))?;
        (component.render)(input)
    }

    /// `on_mount(Placement, ..., mounted)` for a component.
    pub fn emit_mount(&self, name: &str, input: Value, mounted: bool) -> Result<(), Error> {
        let component = self
            .components
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(name)
            .cloned()
            .ok_or_else(|| Error::NotFound(format!("component {name}")))?;
        match component.mount {
            Some(callback) => callback(input, mounted),
            None => Ok(()),
        }
    }

    pub fn route<F>(&self, name: impl Into<String>, render: F) -> Registration
    where
        F: Fn(Value) -> Result<Render, Error> + Send + Sync + 'static,
    {
        let name = name.into();
        self.routes
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(name.clone(), Arc::new(render));
        let routes = self.routes.clone();
        Registration::from_fn(move || {
            routes.write().unwrap_or_else(|e| e.into_inner()).remove(&name);
            Ok(())
        })
    }

    pub fn render_route(&self, name: &str, input: Value) -> Result<Render, Error> {
        let render = self
            .routes
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .get(name)
            .cloned()
            .ok_or_else(|| Error::NotFound(format!("route {name}")))?;
        render(input)
    }
}

impl std::fmt::Debug for TuiDomain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TuiDomain")
            .field("claims", &self.claims().len())
            .finish_non_exhaustive()
    }
}

// ---------------------------------------------------------------------------
// Keymap

#[derive(Clone)]
pub struct KeyCommand {
    pub id: Option<String>,
    pub title: Option<String>,
    pub description: Option<String>,
    pub group: Option<String>,
    pub enabled: bool,
    pub bind: Option<String>,
    pub palette: bool,
    pub slash: Option<String>,
    pub run: Arc<dyn Fn(Option<String>) -> Result<bool, Error> + Send + Sync>,
}

impl Default for KeyLayer {
    fn default() -> Self {
        Self {
            mode: String::new(),
            enabled: true,
            priority: 0,
            commands: Vec::new(),
            bindings: Vec::new(),
        }
    }
}

impl KeyCommand {
    pub fn new<F>(id: impl Into<String>, run: F) -> Self
    where
        F: Fn(Option<String>) -> Result<bool, Error> + Send + Sync + 'static,
    {
        Self {
            id: Some(id.into()),
            title: None,
            description: None,
            group: None,
            enabled: true,
            bind: None,
            palette: true,
            slash: None,
            run: Arc::new(run),
        }
    }

    pub fn bind(mut self, binding: impl Into<String>) -> Self {
        self.bind = Some(binding.into());
        self
    }

    pub fn key(&self) -> String {
        self.id.clone().or_else(|| self.slash.clone()).unwrap_or_default()
    }
}

impl std::fmt::Debug for KeyCommand {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeyCommand")
            .field("id", &self.id)
            .field("bind", &self.bind)
            .field("enabled", &self.enabled)
            .finish_non_exhaustive()
    }
}

#[derive(Clone, Debug)]
pub struct KeyLayer {
    pub mode: String,
    pub enabled: bool,
    pub priority: i32,
    pub commands: Vec<KeyCommand>,
    pub bindings: Vec<String>,
}

#[derive(Clone, Default)]
pub struct KeymapDomain {
    next: Arc<AtomicU64>,
    layers: Arc<std::sync::RwLock<BTreeMap<u64, KeyLayer>>>,
    mode: Arc<std::sync::RwLock<String>>,
    pending: Arc<std::sync::RwLock<Vec<Value>>>,
    active: Arc<std::sync::RwLock<Vec<Value>>>,
}

impl KeymapDomain {
    pub fn new() -> Self {
        Self::default()
    }

    /// `ctx.keymap.layer(factory)` — the native factory is synchronous.
    pub fn layer<F>(&self, factory: F) -> Registration
    where
        F: FnOnce() -> KeyLayer,
    {
        let layer = factory();
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        self.layers.write().unwrap_or_else(|e| e.into_inner()).insert(id, layer);
        let layers = self.layers.clone();
        Registration::from_fn(move || {
            layers.write().unwrap_or_else(|e| e.into_inner()).remove(&id);
            Ok(())
        })
    }

    pub fn layers(&self) -> Vec<KeyLayer> {
        let layers = self.layers.read().unwrap_or_else(|e| e.into_inner());
        let mut values: Vec<_> = layers.values().cloned().collect();
        values.sort_by_key(|layer| layer.priority);
        values
    }

    pub fn dispatch(&self, id: &str, input: Option<String>) -> Result<CommandOutcome, Error> {
        for layer in self.layers() {
            if !layer.enabled {
                continue;
            }
            if let Some(command) = layer.commands.iter().find(|command| command.key() == id && command.enabled) {
                return Ok(CommandOutcome {
                    handled: (command.run)(input)?,
                });
            }
        }
        Err(Error::NotFound(format!("keymap command {id}")))
    }

    pub fn shortcuts(&self, id: &str) -> Vec<String> {
        self.layers()
            .into_iter()
            .flat_map(|layer| layer.commands)
            .filter(|command| command.key() == id)
            .map(|command| command.bind.unwrap_or_default())
            .filter(|binding| !binding.is_empty())
            .collect()
    }

    pub fn commands(&self) -> Vec<Value> {
        self.layers()
            .into_iter()
            .flat_map(|layer| layer.commands)
            .map(|command| {
                json!({
                    "id": command.id,
                    "title": command.title,
                    "description": command.description,
                    "group": command.group,
                    "enabled": command.enabled,
                    "bind": command.bind,
                    "slash": command.slash,
                })
            })
            .collect()
    }

    pub fn pending(&self) -> Vec<Value> {
        self.pending.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set_pending(&self, pending: Vec<Value>) {
        *self.pending.write().unwrap_or_else(|e| e.into_inner()) = pending;
    }

    pub fn active(&self) -> Vec<Value> {
        self.active.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    pub fn set_active(&self, active: Vec<Value>) {
        *self.active.write().unwrap_or_else(|e| e.into_inner()) = active;
    }

    pub fn mode_current(&self) -> String {
        self.mode.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// `keymap.mode.push(mode)` — disposal restores the previous mode.
    pub fn mode_push(&self, mode: impl Into<String>) -> Registration {
        let previous = self.mode_current();
        *self.mode.write().unwrap_or_else(|e| e.into_inner()) = mode.into();
        let current = self.mode.clone();
        Registration::from_fn(move || {
            *current.write().unwrap_or_else(|e| e.into_inner()) = previous.clone();
            Ok(())
        })
    }
}

impl std::fmt::Debug for KeymapDomain {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("KeymapDomain")
            .field("layers", &self.layers().len())
            .field("mode", &self.mode_current())
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn slot_claims_are_ordered_and_replace_is_scoped() {
        let tui = TuiDomain::new();
        let _before = tui.claim(Placement::before("prompt.footer"), |_| Ok(Render::Hide));
        let append = tui.claim(Placement::append("prompt.footer"), |_| Ok(Render::Show(json!("appended"))));
        assert_eq!(tui.resolve("prompt.footer").len(), 2);
        let replace = tui.claim(Placement::replace("prompt.footer"), |_| Ok(Render::Show(json!("replacement"))));
        let resolved = tui.resolve("prompt.footer");
        assert_eq!(resolved.len(), 1);
        assert_eq!(resolved[0].render(json!({})).unwrap(), Render::Show(json!("replacement")));
        replace.dispose_blocking().unwrap();
        assert_eq!(tui.resolve("prompt.footer").len(), 2);
        // An ancestor replacement suppresses descendants regardless of order.
        let _ancestor = tui.claim(Placement::replace("prompt"), |_| Ok(Render::Hide));
        assert_eq!(tui.resolve("prompt.footer.status").len(), 1);
        append.dispose_blocking().unwrap();
    }

    #[test]
    fn renderers_and_keymap_dispose_cleanly() {
        let tui = TuiDomain::new();
        let fence = tui.code_block("latex", |input| {
            Ok(Fenced::Lines {
                lines: vec![json!({"text": input.source.clone()})],
                fg: None,
                drag: false,
            })
        });
        assert!(tui.render_code_block(&Fence {
            key: "k".into(),
            language: "latex".into(),
            width: 80,
            source: "x".into(),
        }).is_some());
        let mounts = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = mounts.clone();
        let component = tui.component("badge", |_| Ok(Render::Hide), Some(move |_, mounted| {
            seen.lock().unwrap().push(mounted);
            Ok(())
        }));
        tui.emit_mount("badge", json!({}), true).unwrap();
        tui.emit_mount("badge", json!({}), false).unwrap();
        assert_eq!(*mounts.lock().unwrap(), vec![true, false]);
        component.dispose_blocking().unwrap();
        assert!(tui.render_component("badge", json!({})).is_err());
        fence.dispose_blocking().unwrap();

        let keymap = KeymapDomain::new();
        let layer = keymap.layer(|| KeyLayer {
            commands: vec![KeyCommand::new("test.command", |_| Ok(true)).bind("ctrl+t")],
            ..KeyLayer::default()
        });
        assert!(keymap.dispatch("test.command", None).unwrap().handled);
        assert_eq!(keymap.shortcuts("test.command"), vec!["ctrl+t"]);
        let mode = keymap.mode_push("insert");
        assert_eq!(keymap.mode_current(), "insert");
        mode.dispose_blocking().unwrap();
        assert_eq!(keymap.mode_current(), "");
        layer.dispose_blocking().unwrap();
        assert!(keymap.dispatch("test.command", None).is_err());
    }
}
