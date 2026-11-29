//! Domains of the plugin setup `Context`, named and ordered like the TS API.

pub mod common;
pub mod rpc;
pub mod runtime;
pub mod transform;
pub mod tool;
pub mod tui;

pub use common::{
    App, HookDomain, LocationInfo, Options, PluginDomain, PluginInfo, ProjectInfo, ValueEditor,
};
pub use rpc::{
    RpcCallContext, RpcDefinition, RpcDomain, RpcErrorFactory, RpcEvent, RpcEvents, RpcHandler,
    RpcMethod, RpcRegistration,
};
pub use runtime::{
    AssertInput, Event, EventDomain, PermissionDomain, PermissionEffect, PermissionEvaluation,
    PermissionRequest, SessionDomain, StorageDomain, StorageEntry, StorageScanOptions,
    StorageScanResult, Subscription,
};
pub use tool::{ToolDomain, ToolEditor};
pub use transform::{
    AgentDomain, AgentEditor, CommandDefinition, CommandDomain, CommandEditor, CommandInvocation,
    CommandOutcome, IntegrationDomain, IntegrationEditor, McpDomain, McpEditor, ModelDefault,
    ModelDomain, ModelEditor, ModelProviderView, ProviderDomain, ProviderEditor, ProviderModels,
    ProviderRecord, ReferenceDomain, ReferenceEditor, SkillDomain, SkillEditor, VcsDomain,
    VcsEditor, WebSearchDomain, WebSearchEditor, WorktreeCreateInput, WorktreeDefinition,
    WorktreeDomain, WorktreeEditor, WorktreeEntry, WorktreeRemoveInput, WorktreeResult,
    WorktreeType,
};
pub use tui::{
    Component, Fence, Fenced, KeyCommand, KeyLayer, KeymapDomain, Placement, Render, SlotClaim,
    SlotKind, TuiDomain,
};
