//! The setup `Context`, with domains named and ordered like the TS API
//! (`promise/plugin.ts` / `effect/plugin.ts`).

use crate::domains::{
    AgentDomain, App, CommandDomain, EventDomain, HookDomain, IntegrationDomain,
    KeymapDomain, LocationInfo, McpDomain, ModelDomain, Options, PermissionDomain, PluginDomain,
    PluginInfo, ProviderDomain, ReferenceDomain, RpcDomain, SessionDomain, SkillDomain,
    StorageDomain, ToolDomain, TuiDomain, VcsDomain, WebSearchDomain, WorktreeDomain,
};
use crate::tool::Registry;
use serde_json::Value;

#[derive(Clone, Debug, Default)]
pub struct ExperimentalContext {
    pub terminal: HookDomain,
    pub generate: HookDomain,
    pub artifact: HookDomain,
    pub automation: HookDomain,
}

#[derive(Clone)]
pub struct Context {
    pub app: App,
    pub location: LocationInfo,
    pub options: Options,
    pub agent: AgentDomain,
    pub aisdk: HookDomain,
    pub command: CommandDomain,
    pub credential: HookDomain,
    pub event: EventDomain,
    pub experimental: ExperimentalContext,
    pub integration: IntegrationDomain,
    pub mcp: McpDomain,
    pub model: ModelDomain,
    /// Deprecated alias of `experimental.generate`, kept for parity.
    pub generate: HookDomain,
    pub permission: PermissionDomain,
    pub plugin: PluginDomain,
    pub provider: ProviderDomain,
    pub reference: ReferenceDomain,
    pub rpc: RpcDomain,
    pub session: SessionDomain,
    pub shell: HookDomain,
    pub skill: SkillDomain,
    pub storage: StorageDomain,
    pub tool: ToolDomain,
    pub vcs: VcsDomain,
    pub websearch: WebSearchDomain,
    pub worktree: WorktreeDomain,
    /// Native equivalent of the TUI `keymap` layer API.
    pub keymap: KeymapDomain,
    /// Native equivalents of the TUI slot/component hooks (no JSX).
    pub tui: TuiDomain,
    plugin_id: String,
}

impl Context {
    pub fn new(id: impl Into<String>, options: Value) -> Self {
        Self::with_registry(id, options, Registry::new())
    }

    pub fn with_registry(id: impl Into<String>, options: Value, registry: Registry) -> Self {
        Self {
            app: App::default(),
            location: LocationInfo::default(),
            options: Options::new(options),
            agent: AgentDomain::default(),
            aisdk: HookDomain::new(),
            command: CommandDomain::default(),
            credential: HookDomain::new(),
            event: EventDomain::new(),
            experimental: ExperimentalContext::default(),
            integration: IntegrationDomain::default(),
            mcp: McpDomain::default(),
            model: ModelDomain::default(),
            generate: HookDomain::new(),
            permission: PermissionDomain::new(),
            plugin: PluginDomain::new(Vec::new()),
            provider: ProviderDomain::new(),
            reference: ReferenceDomain::default(),
            rpc: RpcDomain::new(),
            session: SessionDomain::default(),
            shell: HookDomain::new(),
            skill: SkillDomain::default(),
            storage: StorageDomain::new(),
            tool: ToolDomain::new(registry),
            vcs: VcsDomain::default(),
            websearch: WebSearchDomain::default(),
            worktree: WorktreeDomain::default(),
            keymap: KeymapDomain::new(),
            tui: TuiDomain::new(),
            plugin_id: id.into(),
        }
    }

    pub fn plugin_id(&self) -> &str {
        &self.plugin_id
    }

    pub fn with_app(mut self, app: App) -> Self {
        self.app = app;
        self
    }

    pub fn with_location(mut self, location: &Value) -> Self {
        self.location = LocationInfo::from_json(location);
        self
    }

    pub fn with_plugin_infos(&mut self, entries: Vec<PluginInfo>) {
        self.plugin.set(entries);
    }

    /// Rerun every stateful transform. Domains with no transforms are no-ops.
    pub fn reload_all(&self) -> Result<(), crate::error::Error> {
        self.tool.reload()?;
        self.agent.reload()?;
        self.command.reload()?;
        self.integration.reload()?;
        self.mcp.reload()?;
        self.model.reload()?;
        self.provider.reload()?;
        self.reference.reload()?;
        self.skill.reload()?;
        self.vcs.reload()?;
        self.websearch.reload()?;
        self.worktree.reload()
    }
}

impl std::fmt::Debug for Context {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Context")
            .field("plugin_id", &self.plugin_id)
            .field("app", &self.app)
            .field("options", &self.options)
            .finish_non_exhaustive()
    }
}
