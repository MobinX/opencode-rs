//! Server events matching the TS opencode wire vocabulary.
//!
//! Each event carries a `data` payload; the SSE wire wraps it as
//! `{ id, created (epoch ms), type, data }` with `data: {...}\n\n` frames.
//! The variant list mirrors the `Server` manifest assembled in TS
//! `packages/schema/src/event-manifest.ts` plus the legacy `file.edited` event
//! used by the V1 compatibility surface.
//!
//! Existing variant names and wire names are intentionally kept stable: new
//! entries are additive so older clients keep receiving the frames they know.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::OnceLock;

/// Generate the enum, its serde wire names and `Event::name()` from one table.
macro_rules! event_vocabulary {
    ($( ($variant:ident, $wire:literal) ),+ $(,)?) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum Event {
            $( #[serde(rename = $wire)] $variant, )+
        }

        impl Event {
            /// The exact string emitted in the SSE `type` field.
            pub fn name(&self) -> &'static str {
                match self {
                    $( Self::$variant => $wire, )+
                }
            }
        }
    };
}

event_vocabulary! {
    // ---- Established core vocabulary (keep these wire names stable) ----
    (SessionPermissions, "session.permissions"),
    (PermissionAsked, "permission.asked"),
    (PermissionReplied, "permission.replied"),
    (SessionCreated, "session.created"),
    (SessionDeleted, "session.deleted"),
    (SessionRenamed, "session.renamed"),
    (SessionUpdated, "session.updated"),
    (SessionError, "session.error"),
    (SessionInboxEnqueued, "session.inbox.enqueued"),
    (SessionInboxDelivered, "session.inbox.delivered"),
    (SessionExecutionStarted, "session.execution.started"),
    (SessionExecutionSucceeded, "session.execution.succeeded"),
    (SessionExecutionFailed, "session.execution.failed"),
    (SessionExecutionInterrupted, "session.execution.interrupted"),
    (SessionStepStarted, "session.step.started"),
    (SessionStepStreamed, "session.step.streamed"),
    (SessionStepEnded, "session.step.ended"),
    (SessionStepFailed, "session.step.failed"),
    (SessionUsageUpdated, "session.usage.updated"),
    (SessionTextStarted, "session.text.started"),
    (SessionTextDelta, "session.text.delta"),
    (SessionTextEnded, "session.text.ended"),
    (SessionToolInputStarted, "session.tool.input.started"),
    (SessionToolInputEnded, "session.tool.input.ended"),
    (SessionToolCalled, "session.tool.called"),
    (SessionToolSuccess, "session.tool.success"),
    (SessionToolFailed, "session.tool.failed"),
    (ProjectUpdated, "project.updated"),
    (ServerConnected, "server.connected"),

    // ---- session-event.ts (coreDefinitions) ----
    (SessionAgentSelected, "session.agent.selected"),
    (SessionModelSelected, "session.model.selected"),
    (SessionMoved, "session.moved"),
    (SessionMetadataUpdated, "session.metadata.updated"),
    (SessionViewed, "session.viewed"),
    (SessionArchived, "session.archived"),
    (SessionUnarchived, "session.unarchived"),
    (SessionMessageContentUpdated, "session.message.content.updated"),
    (SessionUsageRecorded, "session.usage.recorded"),
    (SessionForked, "session.forked"),
    (SessionInboxCancelled, "session.inbox.cancelled"),
    (SessionInboxDeliveryChanged, "session.inbox.delivery.changed"),
    (SessionInstructionsUpdated, "session.instructions.updated"),
    (SessionSynthetic, "session.synthetic"),
    (SessionSkillActivated, "session.skill.activated"),
    (SessionShellStarted, "session.shell.started"),
    (SessionShellEnded, "session.shell.ended"),
    (SessionStepFirstToken, "session.step.first-token"),
    (SessionReasoningStarted, "session.reasoning.started"),
    (SessionReasoningDelta, "session.reasoning.delta"),
    (SessionReasoningEnded, "session.reasoning.ended"),
    (SessionToolInputDelta, "session.tool.input.delta"),
    (SessionToolProgress, "session.tool.progress"),
    (SessionRetryScheduled, "session.retry.scheduled"),
    (SessionCompactionStarted, "session.compaction.started"),
    (SessionCompactionDelta, "session.compaction.delta"),
    (SessionCompactionEnded, "session.compaction.ended"),
    (SessionCompactionFailed, "session.compaction.failed"),
    (SessionRevertStaged, "session.revert.staged"),
    (SessionRevertCleared, "session.revert.cleared"),
    (SessionRevertCommitted, "session.revert.committed"),

    // ---- foundationDefinitions ----
    (LocationShutdown, "location.shutdown"),
    (ModelsDevRefreshed, "models-dev.refreshed"),
    (CredentialUpdated, "credential.updated"),
    (CredentialSwitched, "credential.switched"),
    (IntegrationUpdated, "integration.updated"),
    (ProviderUpdated, "provider.updated"),
    (ModelUpdated, "model.updated"),
    (AgentUpdated, "agent.updated"),

    // ---- featureDefinitions ----
    (FilesystemChanged, "filesystem.changed"),
    (FileEdited, "file.edited"),
    (ReferenceUpdated, "reference.updated"),
    (PluginUpdated, "plugin.updated"),
    (WorktreeUpdated, "worktree.updated"),
    (WorktreeResolved, "worktree.resolved"),
    (WorktreeReady, "worktree.ready"),
    (WorktreeFailed, "worktree.failed"),
    (CommandUpdated, "command.updated"),
    (ConfigUpdated, "config.updated"),
    (SkillUpdated, "skill.updated"),
    (PtyCreated, "pty.created"),
    (PtyUpdated, "pty.updated"),
    (PtyExited, "pty.exited"),
    (PtyDeleted, "pty.deleted"),
    (PersistentPtyAdded, "persistent-pty.added"),
    (PersistentPtyRemoved, "persistent-pty.removed"),
    (PersistentPtyUpdated, "persistent-pty.updated"),
    (ShellCreated, "shell.created"),
    (ShellExited, "shell.exited"),
    (ShellDeleted, "shell.deleted"),
    (ExperimentalJobUpdated, "experimental.job.updated"),
    (FormCreated, "form.created"),
    (FormReplied, "form.replied"),
    (FormCancelled, "form.cancelled"),
    (WebsearchUpdated, "websearch.updated"),
    (ExperimentalPushUpdated, "experimental.push.updated"),
    (ArtifactUpdated, "artifact.updated"),
    (ExperimentalSpaceResync, "experimental.space.resync"),
    (ExperimentalSpaceUpdated, "experimental.space.updated"),
    (ExperimentalSpaceDeleted, "experimental.space.deleted"),

    // ---- current TUI/infra events the public stream forwards ----
    (SessionStatus, "session.status"),
    (SessionIdle, "session.idle"),
    (TuiPromptAppend, "tui.prompt.append"),
    (TuiCommandExecute, "tui.command.execute"),
    (TuiToastShow, "tui.toast.show"),
    (TuiSessionSelect, "tui.session.select"),
    (InstallationUpdated, "installation.updated"),
    (InstallationUpdateAvailable, "installation.update-available"),
    (VcsBranchUpdated, "vcs.branch.updated"),
    (McpToolsChanged, "mcp.tools.changed"),
    (McpResourcesChanged, "mcp.resources.changed"),
    (McpStatusChanged, "mcp.status.changed"),
    (ExperimentalMcpEvent, "experimental.mcp.event"),
    (ExperimentalMcpSubscriptionChanged, "experimental.mcp.subscription.changed"),
    (WorkspaceReady, "workspace.ready"),
    (WorkspaceFailed, "workspace.failed"),
    (WorkspaceStatus, "workspace.status"),
    (LspUpdated, "lsp.updated"),
    (GlobalDisposed, "global.disposed"),
}

/// A published event with its payload (the envelope's `data` value).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Payload {
    #[serde(rename = "type")]
    pub r#type: Event,
    pub data: Value,
}

/// Out-of-band notifications published by tools (notably the background shell
/// tool) that have no session `Bus` at hand. The server SSE loop subscribes to
/// this channel so notifications reach clients without polling.
static NOTIFICATION_BUS: OnceLock<crate::bus::Bus> = OnceLock::new();

fn notification_bus() -> &'static crate::bus::Bus {
    NOTIFICATION_BUS.get_or_init(crate::bus::Bus::new)
}

/// Publish a tool-originated notification (e.g. a finished background shell).
pub fn publish_notification(payload: Payload) {
    notification_bus().publish(payload);
}

/// Subscribe to tool-originated notifications. Used by the HTTP event feed.
pub fn subscribe_notifications() -> tokio::sync::broadcast::Receiver<Payload> {
    notification_bus().subscribe()
}

#[allow(non_snake_case)]
mod shape {
    use serde_json::{json, Value};

    /// Random two-word slug like TS `session.slug` ("neon-lagoon").
    pub fn slug() -> String {
        const A: [&str; 16] = [
            "neon", "amber", "quiet", "swift", "lunar", "brave", "ivory", "crisp",
            "vivid", "noble", "rapid", "solar", "misty", "bold", "frost", "opal",
        ];
        const B: [&str; 16] = [
            "lagoon", "harbor", "meadow", "summit", "canyon", "forest", "reef", "prairie",
            "glacier", "valley", "island", "tundra", "basin", "ridge", "delta", "grove",
        ];
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.subsec_nanos() as usize)
            .unwrap_or(0);
        format!("{}-{}", A[seed % 16], B[(seed / 7 + 3) % 16])
    }

    pub fn session_created(id: &str, directory: &str, project_id: &str, title: &str) -> Value {
        json!({
            "sessionID": id,
            "slug": slug(),
            "version": crate::event::SERVER_VERSION,
            "projectID": project_id,
            "location": { "directory": directory },
            "subpath": "",
            "title": title,
        })
    }

    pub fn project_updated(project_id: &str, directory: &str) -> Value {
        json!({
            "id": project_id,
            "canonical": directory,
            "vcs": "git",
            "time": { "created": opencode_util::now_ms(), "updated": opencode_util::now_ms(), "active": opencode_util::now_ms() },
            "sandboxes": [],
        })
    }

    pub fn session_deleted(id: &str) -> Value {
        json!({ "info": id })
    }

    pub fn session_error(error: Option<Value>) -> Value {
        json!({ "error": error })
    }

    pub fn execution_started(sessionID: &str) -> Value {
        json!({ "sessionID": sessionID })
    }

    pub fn inbox_enqueued(inbox_id: &str, session_id: &str, text: &str, delivery: &str) -> Value {
        json!({
            "inboxID": inbox_id,
            "sessionID": session_id,
            "item": { "type": "user", "payload": { "text": text }, "delivery": delivery },
        })
    }

    pub fn inbox_delivered(session_id: &str, inbox_id: &str) -> Value {
        json!({ "sessionID": session_id, "inboxID": inbox_id })
    }

    pub fn step_started(
        sessionID: &str,
        assistantMessageID: &str,
        agent: &str,
        model: Value,
        snapshot: &str,
    ) -> Value {
        json!({
            "sessionID": sessionID,
            "assistantMessageID": assistantMessageID,
            "agent": agent,
            "model": model,
            "snapshot": snapshot,
            "started": opencode_util::now_ms(),
        })
    }

    pub fn step_streamed(sessionID: &str, assistantMessageID: &str) -> Value {
        json!({ "sessionID": sessionID, "assistantMessageID": assistantMessageID })
    }

    pub fn step_ended(
        sessionID: &str,
        assistantMessageID: &str,
        finish: &str,
        raw_finish: &str,
        tokens: Value,
        cost: f64,
        snapshot: &str,
    ) -> Value {
        json!({
            "sessionID": sessionID,
            "assistantMessageID": assistantMessageID,
            "finish": finish,
            "rawFinish": raw_finish,
            "tokens": tokens,
            "cost": cost,
            "snapshot": snapshot,
            "files": [],
        })
    }

    pub fn usage_updated(sessionID: &str, cost: f64, tokens: Value) -> Value {
        json!({ "sessionID": sessionID, "cost": cost, "tokens": tokens })
    }

    pub fn text_started(sessionID: &str, assistantMessageID: &str, ordinal: usize) -> Value {
        json!({ "sessionID": sessionID, "assistantMessageID": assistantMessageID, "ordinal": ordinal })
    }

    pub fn text_delta(sessionID: &str, assistantMessageID: &str, ordinal: usize, delta: &str) -> Value {
        json!({
            "sessionID": sessionID,
            "assistantMessageID": assistantMessageID,
            "ordinal": ordinal,
            "delta": delta,
        })
    }

    pub fn text_ended(sessionID: &str, assistantMessageID: &str, ordinal: usize, text: &str) -> Value {
        json!({
            "sessionID": sessionID,
            "assistantMessageID": assistantMessageID,
            "ordinal": ordinal,
            "text": text,
        })
    }

    pub fn tool_input_started(sessionID: &str, assistantMessageID: &str, id: &str, name: &str) -> Value {
        json!({ "sessionID": sessionID, "assistantMessageID": assistantMessageID, "id": id, "name": name })
    }

    pub fn tool_input_ended(sessionID: &str, assistantMessageID: &str, id: &str, text: &str) -> Value {
        json!({ "sessionID": sessionID, "assistantMessageID": assistantMessageID, "id": id, "text": text })
    }

    pub fn tool_called(sessionID: &str, assistantMessageID: &str, id: &str, input: Value) -> Value {
        json!({ "sessionID": sessionID, "assistantMessageID": assistantMessageID, "id": id, "input": input, "executed": false })
    }

    pub fn tool_success(sessionID: &str, assistantMessageID: &str, id: &str, content: Value, metadata: Value) -> Value {
        json!({ "sessionID": sessionID, "assistantMessageID": assistantMessageID, "id": id, "content": content, "metadata": metadata, "executed": false })
    }

    pub fn tool_failed(sessionID: &str, assistantMessageID: &str, id: &str, error: Value) -> Value {
        json!({ "sessionID": sessionID, "assistantMessageID": assistantMessageID, "id": id, "error": error })
    }

    pub fn permission_asked(ask: Value) -> Value {
        ask
    }

    pub fn permission_replied(sessionID: &str, requestID: &str, response: &str) -> Value {
        json!({
            "sessionID": sessionID,
            "requestID": requestID,
            "response": response,
        })
    }

    pub fn session_error_event(sessionID: &str, error: Value) -> Value {
        json!({ "sessionID": sessionID, "error": error })
    }

    /// Real `permission.asked` payload: the `Permission.Request` wire shape.
    pub fn permission_asked_wire(request: Value) -> Value {
        request
    }

    /// Real `permission.replied` payload: `{ sessionID, requestID, reply }`.
    pub fn permission_replied_wire(sessionID: &str, requestID: &str, reply: &str) -> Value {
        json!({
            "sessionID": sessionID,
            "requestID": requestID,
            "reply": reply,
        })
    }
}

pub use shape::slug;

// ---------------------------------------------------------------------------
// Established constructors (unchanged signatures).
// ---------------------------------------------------------------------------

pub fn permission_asked(ask: Value) -> Payload { p(Event::SessionPermissions, shape::permission_asked(ask)) }
pub fn permission_replied(session_id: &str, request_id: &str, response: &str) -> Payload { p(Event::SessionPermissions, shape::permission_replied(session_id, request_id, response)) }
/// Current TS event: `permission.asked` with a `Permission.Request` payload.
pub fn permission_asked_event(request: Value) -> Payload { p(Event::PermissionAsked, shape::permission_asked_wire(request)) }
/// Current TS event: `permission.replied` with `{ sessionID, requestID, reply }`.
pub fn permission_replied_event(session_id: &str, request_id: &str, reply: &str) -> Payload { p(Event::PermissionReplied, shape::permission_replied_wire(session_id, request_id, reply)) }
pub fn session_created(id: &str, directory: &str, project_id: &str, title: &str) -> Payload { p(Event::SessionCreated, shape::session_created(id, directory, project_id, title)) }
pub fn project_updated(project_id: &str, directory: &str) -> Payload { p(Event::ProjectUpdated, shape::project_updated(project_id, directory)) }
pub fn session_deleted(id: &str) -> Payload { p(Event::SessionDeleted, shape::session_deleted(id)) }
pub fn session_updated(info: Value) -> Payload { p(Event::SessionUpdated, serde_json::json!({ "info": info })) }
pub fn session_renamed(session_id: &str, title: &str) -> Payload { p(Event::SessionRenamed, serde_json::json!({ "sessionID": session_id, "title": title })) }
pub fn session_error(error: Option<Value>) -> Payload { p(Event::SessionError, shape::session_error(error)) }
pub fn execution_started(session_id: &str) -> Payload { p(Event::SessionExecutionStarted, shape::execution_started(session_id)) }
pub fn execution_succeeded(session_id: &str) -> Payload { p(Event::SessionExecutionSucceeded, shape::execution_started(session_id)) }
pub fn execution_failed(session_id: &str, error: Value) -> Payload { p(Event::SessionExecutionFailed, shape::session_error_event(session_id, error)) }
pub fn execution_interrupted(session_id: &str) -> Payload { p(Event::SessionExecutionInterrupted, shape::execution_started(session_id)) }
pub fn inbox_enqueued(inbox_id: &str, session_id: &str, text: &str, delivery: &str) -> Payload { p(Event::SessionInboxEnqueued, shape::inbox_enqueued(inbox_id, session_id, text, delivery)) }
pub fn inbox_delivered(session_id: &str, inbox_id: &str) -> Payload { p(Event::SessionInboxDelivered, shape::inbox_delivered(session_id, inbox_id)) }
pub fn step_started(session_id: &str, assistant_message_id: &str, agent: &str, model: Value, snapshot: &str) -> Payload { p(Event::SessionStepStarted, shape::step_started(session_id, assistant_message_id, agent, model, snapshot)) }
pub fn step_streamed(session_id: &str, assistant_message_id: &str) -> Payload { p(Event::SessionStepStreamed, shape::step_streamed(session_id, assistant_message_id)) }
pub fn step_ended(session_id: &str, assistant_message_id: &str, finish: &str, raw_finish: &str, tokens: Value, cost: f64, snapshot: &str) -> Payload { p(Event::SessionStepEnded, shape::step_ended(session_id, assistant_message_id, finish, raw_finish, tokens, cost, snapshot)) }
pub fn usage_updated(session_id: &str, cost: f64, tokens: Value) -> Payload { p(Event::SessionUsageUpdated, shape::usage_updated(session_id, cost, tokens)) }
pub fn text_started(session_id: &str, assistant_message_id: &str, ordinal: usize) -> Payload { p(Event::SessionTextStarted, shape::text_started(session_id, assistant_message_id, ordinal)) }
pub fn text_delta(session_id: &str, assistant_message_id: &str, ordinal: usize, delta: &str) -> Payload { p(Event::SessionTextDelta, shape::text_delta(session_id, assistant_message_id, ordinal, delta)) }
pub fn text_ended(session_id: &str, assistant_message_id: &str, ordinal: usize, text: &str) -> Payload { p(Event::SessionTextEnded, shape::text_ended(session_id, assistant_message_id, ordinal, text)) }
pub fn tool_input_started(session_id: &str, assistant_message_id: &str, id: &str, name: &str) -> Payload { p(Event::SessionToolInputStarted, shape::tool_input_started(session_id, assistant_message_id, id, name)) }
pub fn tool_input_ended(session_id: &str, assistant_message_id: &str, id: &str, text: &str) -> Payload { p(Event::SessionToolInputEnded, shape::tool_input_ended(session_id, assistant_message_id, id, text)) }
pub fn tool_called(session_id: &str, assistant_message_id: &str, id: &str, input: Value) -> Payload { p(Event::SessionToolCalled, shape::tool_called(session_id, assistant_message_id, id, input)) }
pub fn tool_success(session_id: &str, assistant_message_id: &str, id: &str, content: Value, metadata: Value) -> Payload { p(Event::SessionToolSuccess, shape::tool_success(session_id, assistant_message_id, id, content, metadata)) }
pub fn tool_failed(session_id: &str, assistant_message_id: &str, id: &str, error: Value) -> Payload { p(Event::SessionToolFailed, shape::tool_failed(session_id, assistant_message_id, id, error)) }
pub fn server_connected() -> Payload { p(Event::ServerConnected, serde_json::json!({})) }
pub fn pty_started(id: &str) -> Payload { p(Event::SessionToolCalled, serde_json::json!({ "pty": id, "status": "started" })) }
pub fn pty_stopped(id: &str) -> Payload { p(Event::SessionToolCalled, serde_json::json!({ "pty": id, "status": "stopped" })) }

/// Build any vocabulary event with an explicit payload. Handy for events whose
/// producer lives in another crate (plugins, ACP bridges, server handlers).
pub fn typed(event: Event, data: Value) -> Payload { p(event, data) }

// ---------------------------------------------------------------------------
// Additional TS vocabulary: session events.
// ---------------------------------------------------------------------------

pub fn session_agent_selected(session_id: &str, agent: &str, previous: Option<&str>) -> Payload {
    let mut data = json!({ "sessionID": session_id, "agent": agent });
    if let Some(previous) = previous {
        data["previous"] = json!(previous);
    }
    p(Event::SessionAgentSelected, data)
}

pub fn session_model_selected(session_id: &str, model: Value, previous: Option<Value>) -> Payload {
    let mut data = json!({ "sessionID": session_id, "model": model });
    if let Some(previous) = previous {
        data["previous"] = previous;
    }
    p(Event::SessionModelSelected, data)
}

pub fn session_moved(session_id: &str, directory: &str) -> Payload {
    p(Event::SessionMoved, json!({ "sessionID": session_id, "directory": directory }))
}

pub fn session_metadata_updated(session_id: &str, metadata: Value) -> Payload {
    p(Event::SessionMetadataUpdated, json!({ "sessionID": session_id, "metadata": metadata }))
}

pub fn session_viewed(session_id: &str, idle: i64) -> Payload {
    p(Event::SessionViewed, json!({ "sessionID": session_id, "idle": idle }))
}

pub fn session_archived(session_id: &str) -> Payload {
    p(Event::SessionArchived, json!({ "sessionID": session_id }))
}

pub fn session_unarchived(session_id: &str) -> Payload {
    p(Event::SessionUnarchived, json!({ "sessionID": session_id }))
}

pub fn session_forked(session_id: &str, parent_id: &str, boundary: Option<&str>) -> Payload {
    let mut data = json!({ "sessionID": session_id, "parentID": parent_id });
    if let Some(boundary) = boundary {
        data["boundary"] = json!({ "type": "before", "messageID": boundary });
    }
    p(Event::SessionForked, data)
}

pub fn session_inbox_cancelled(session_id: &str, inbox_id: &str) -> Payload {
    p(Event::SessionInboxCancelled, json!({ "sessionID": session_id, "inboxID": inbox_id }))
}

pub fn session_inbox_delivery_changed(session_id: &str, inbox_id: &str, delivery: &str) -> Payload {
    p(Event::SessionInboxDeliveryChanged, json!({
        "sessionID": session_id, "inboxID": inbox_id, "delivery": delivery,
    }))
}

pub fn session_instructions_updated(session_id: &str, delta: Value, text: Option<&str>) -> Payload {
    let mut data = json!({ "sessionID": session_id, "delta": delta });
    if let Some(text) = text {
        data["text"] = json!(text);
    }
    p(Event::SessionInstructionsUpdated, data)
}

/// `session.synthetic` — the durable notification TS uses for background work
/// (see `ShellTool.notify`). `metadata` carries the structured result so a
/// client can render it without parsing the text.
pub fn session_synthetic(session_id: &str, text: &str, description: Option<&str>, metadata: Option<Value>) -> Payload {
    let mut data = json!({ "sessionID": session_id, "text": text });
    if let Some(description) = description {
        data["description"] = json!(description);
    }
    if let Some(metadata) = metadata {
        data["metadata"] = metadata;
    }
    p(Event::SessionSynthetic, data)
}

pub fn session_skill_activated(session_id: &str, id: &str, name: &str, text: &str) -> Payload {
    p(Event::SessionSkillActivated, json!({
        "sessionID": session_id, "id": id, "name": name, "text": text,
    }))
}

pub fn session_shell_started(session_id: &str, shell: Value) -> Payload {
    p(Event::SessionShellStarted, json!({ "sessionID": session_id, "shell": shell }))
}

pub fn session_shell_ended(session_id: &str, shell: Value, output: Value) -> Payload {
    p(Event::SessionShellEnded, json!({ "sessionID": session_id, "shell": shell, "output": output }))
}

pub fn step_first_token(session_id: &str, assistant_message_id: &str) -> Payload {
    p(Event::SessionStepFirstToken, json!({
        "sessionID": session_id, "assistantMessageID": assistant_message_id,
    }))
}

pub fn reasoning_started(session_id: &str, assistant_message_id: &str, ordinal: usize, native: Option<Value>) -> Payload {
    let mut data = json!({
        "sessionID": session_id, "assistantMessageID": assistant_message_id, "ordinal": ordinal,
    });
    if let Some(native) = native {
        data["native"] = native;
    }
    p(Event::SessionReasoningStarted, data)
}

pub fn reasoning_delta(session_id: &str, assistant_message_id: &str, ordinal: usize, delta: &str) -> Payload {
    p(Event::SessionReasoningDelta, json!({
        "sessionID": session_id, "assistantMessageID": assistant_message_id,
        "ordinal": ordinal, "delta": delta,
    }))
}

pub fn reasoning_ended(session_id: &str, assistant_message_id: &str, ordinal: usize, text: &str, native: Option<Value>) -> Payload {
    let mut data = json!({
        "sessionID": session_id, "assistantMessageID": assistant_message_id,
        "ordinal": ordinal, "text": text,
    });
    if let Some(native) = native {
        data["native"] = native;
    }
    p(Event::SessionReasoningEnded, data)
}

pub fn tool_input_delta(session_id: &str, assistant_message_id: &str, id: &str, delta: &str) -> Payload {
    p(Event::SessionToolInputDelta, json!({
        "sessionID": session_id, "assistantMessageID": assistant_message_id,
        "id": id, "delta": delta,
    }))
}

pub fn tool_progress(session_id: &str, assistant_message_id: &str, id: &str, metadata: Value) -> Payload {
    p(Event::SessionToolProgress, json!({
        "sessionID": session_id, "assistantMessageID": assistant_message_id,
        "id": id, "metadata": metadata,
    }))
}

pub fn retry_scheduled(session_id: &str, assistant_message_id: &str, attempt: u32, at: i64, error: Value) -> Payload {
    p(Event::SessionRetryScheduled, json!({
        "sessionID": session_id, "assistantMessageID": assistant_message_id,
        "attempt": attempt, "at": at, "error": error,
    }))
}

pub fn compaction_started(session_id: &str, reason: &str, input_id: Option<&str>) -> Payload {
    let mut data = json!({ "sessionID": session_id, "reason": reason });
    if let Some(input_id) = input_id {
        data["inputID"] = json!(input_id);
    }
    p(Event::SessionCompactionStarted, data)
}

pub fn compaction_delta(session_id: &str, text: &str) -> Payload {
    p(Event::SessionCompactionDelta, json!({ "sessionID": session_id, "text": text }))
}

pub fn compaction_ended(session_id: &str, reason: &str, model: Value, native: Option<Value>, text: &str, cost: f64, tokens: Value) -> Payload {
    let mut data = json!({
        "sessionID": session_id, "reason": reason, "model": model,
        "text": text, "cost": cost, "tokens": tokens,
    });
    if let Some(native) = native {
        data["native"] = native;
    }
    p(Event::SessionCompactionEnded, data)
}

pub fn compaction_failed(session_id: &str, reason: &str, error: Value, input_id: Option<&str>, cost: f64, tokens: Value) -> Payload {
    let mut data = json!({
        "sessionID": session_id, "reason": reason, "error": error,
        "cost": cost, "tokens": tokens,
    });
    if let Some(input_id) = input_id {
        data["inputID"] = json!(input_id);
    }
    p(Event::SessionCompactionFailed, data)
}

pub fn revert_staged(session_id: &str, revert: Value) -> Payload {
    p(Event::SessionRevertStaged, json!({ "sessionID": session_id, "revert": revert }))
}

pub fn revert_cleared(session_id: &str) -> Payload {
    p(Event::SessionRevertCleared, json!({ "sessionID": session_id }))
}

pub fn revert_committed(session_id: &str, to: &str) -> Payload {
    p(Event::SessionRevertCommitted, json!({ "sessionID": session_id, "to": to }))
}

pub fn session_status(session_id: &str, status: Value) -> Payload {
    p(Event::SessionStatus, json!({ "sessionID": session_id, "status": status }))
}

pub fn session_idle(session_id: &str) -> Payload {
    p(Event::SessionIdle, json!({ "sessionID": session_id }))
}

// ---------------------------------------------------------------------------
// Additional TS vocabulary: foundation + feature events.
// ---------------------------------------------------------------------------

macro_rules! empty_event {
    ($( $fn_name:ident, $variant:ident ),+ $(,)?) => {
        $( pub fn $fn_name() -> Payload { p(Event::$variant, json!({})) } )+
    };
}

empty_event!(agent_updated, AgentUpdated);
empty_event!(model_updated, ModelUpdated);
empty_event!(provider_updated, ProviderUpdated);
empty_event!(config_updated, ConfigUpdated);
empty_event!(command_updated, CommandUpdated);
empty_event!(skill_updated, SkillUpdated);
empty_event!(plugin_updated, PluginUpdated);
empty_event!(reference_updated, ReferenceUpdated);
empty_event!(websearch_updated, WebsearchUpdated);
empty_event!(credential_updated, CredentialUpdated);
empty_event!(credential_switched, CredentialSwitched);
empty_event!(integration_updated, IntegrationUpdated);
empty_event!(models_dev_refreshed, ModelsDevRefreshed);
empty_event!(location_shutdown, LocationShutdown);
empty_event!(global_disposed, GlobalDisposed);
empty_event!(experimental_push_updated, ExperimentalPushUpdated);
empty_event!(installation_updated, InstallationUpdated);
empty_event!(installation_update_available, InstallationUpdateAvailable);
empty_event!(vcs_branch_updated, VcsBranchUpdated);
empty_event!(mcp_status_changed, McpStatusChanged);
empty_event!(mcp_resources_changed, McpResourcesChanged);
empty_event!(mcp_tools_changed, McpToolsChanged);
empty_event!(lsp_updated, LspUpdated);

pub fn artifact_updated(info: Value) -> Payload { p(Event::ArtifactUpdated, json!({ "info": info })) }

pub fn filesystem_changed(file: &str, kind: &str) -> Payload {
    p(Event::FilesystemChanged, json!({ "file": file, "event": kind }))
}

pub fn file_edited(file: &str) -> Payload {
    p(Event::FileEdited, json!({ "file": file }))
}

pub fn worktree_updated(project_id: &str) -> Payload {
    p(Event::WorktreeUpdated, json!({ "projectID": project_id }))
}

pub fn worktree_resolved(project_id: &str, directory: &str, previous: &str) -> Payload {
    p(Event::WorktreeResolved, json!({
        "projectID": project_id, "directory": directory, "previous": previous,
    }))
}

pub fn worktree_ready(info: Value) -> Payload { p(Event::WorktreeReady, json!({ "info": info })) }
pub fn worktree_failed(error: Value) -> Payload { p(Event::WorktreeFailed, json!({ "error": error })) }

pub fn pty_created(info: Value) -> Payload { p(Event::PtyCreated, json!({ "info": info })) }
pub fn pty_updated(info: Value) -> Payload { p(Event::PtyUpdated, json!({ "info": info })) }
pub fn pty_exited(id: &str, exit_code: i64) -> Payload { p(Event::PtyExited, json!({ "id": id, "exitCode": exit_code })) }
pub fn pty_deleted(id: &str) -> Payload { p(Event::PtyDeleted, json!({ "id": id })) }

pub fn persistent_pty_added(session_id: &str, terminal: Value) -> Payload { p(Event::PersistentPtyAdded, json!({ "sessionID": session_id, "terminal": terminal })) }
pub fn persistent_pty_removed(session_id: &str, pty_id: &str) -> Payload { p(Event::PersistentPtyRemoved, json!({ "sessionID": session_id, "ptyID": pty_id })) }
pub fn persistent_pty_updated(session_id: &str, terminal: Value) -> Payload { p(Event::PersistentPtyUpdated, json!({ "sessionID": session_id, "terminal": terminal })) }

pub fn shell_created(info: Value) -> Payload { p(Event::ShellCreated, json!({ "info": info })) }
pub fn shell_exited(id: &str, exit: Option<f64>, status: &str) -> Payload {
    let mut data = json!({ "id": id, "status": status });
    if let Some(exit) = exit {
        data["exit"] = json!(exit);
    }
    p(Event::ShellExited, data)
}
pub fn shell_deleted(id: &str) -> Payload { p(Event::ShellDeleted, json!({ "id": id })) }

pub fn experimental_job_updated(info: Value) -> Payload { p(Event::ExperimentalJobUpdated, json!({ "info": info })) }
pub fn experimental_mcp_event(event: Value) -> Payload { p(Event::ExperimentalMcpEvent, event) }
pub fn experimental_space_resync(space: &str) -> Payload { p(Event::ExperimentalSpaceResync, json!({ "space": space })) }
pub fn experimental_space_updated(space: &str) -> Payload { p(Event::ExperimentalSpaceUpdated, json!({ "space": space })) }
pub fn experimental_space_deleted(space: &str) -> Payload { p(Event::ExperimentalSpaceDeleted, json!({ "space": space })) }
pub fn workspace_ready(workspace: Value) -> Payload { p(Event::WorkspaceReady, json!({ "workspace": workspace })) }
pub fn workspace_failed(error: Value) -> Payload { p(Event::WorkspaceFailed, json!({ "error": error })) }
pub fn workspace_status(status: Value) -> Payload { p(Event::WorkspaceStatus, status) }
pub fn tui_prompt_append(text: &str) -> Payload { p(Event::TuiPromptAppend, json!({ "text": text })) }
pub fn tui_command_execute(command: &str) -> Payload { p(Event::TuiCommandExecute, json!({ "command": command })) }
pub fn tui_toast_show(toast: Value) -> Payload { p(Event::TuiToastShow, toast) }
pub fn tui_session_select(session_id: &str) -> Payload { p(Event::TuiSessionSelect, json!({ "sessionID": session_id })) }

pub fn form_created(form: Value) -> Payload { p(Event::FormCreated, json!({ "form": form })) }
pub fn form_replied(id: &str, session_id: &str, answer: Value) -> Payload {
    p(Event::FormReplied, json!({ "id": id, "sessionID": session_id, "answer": answer }))
}
pub fn form_cancelled(id: &str, session_id: &str) -> Payload {
    p(Event::FormCancelled, json!({ "id": id, "sessionID": session_id }))
}

pub fn message_content_updated(session_id: &str, message_id: &str, content: Value) -> Payload {
    p(Event::SessionMessageContentUpdated, json!({
        "sessionID": session_id, "messageID": message_id, "content": content,
    }))
}

pub fn usage_recorded(session_id: &str, source: &str, cost: f64, tokens: Value) -> Payload {
    p(Event::SessionUsageRecorded, json!({
        "sessionID": session_id, "source": source, "cost": cost, "tokens": tokens,
    }))
}

fn p(r#type: Event, data: Value) -> Payload {
    Payload { r#type, data }
}

/// Version the TS server reports on the wire.
pub const SERVER_VERSION: &str = "2.2.0";

impl Payload {
    /// SSE envelope as a JSON value (used by the HTTP event feed).
    pub fn to_value(&self, id: &str) -> Value {
        let mut frame = json!({
            "id": id,
            "type": self.r#type.name(),
            "data": self.data,
        });
        // `server.connected` carries no `created` on the TS wire.
        if self.r#type != Event::ServerConnected {
            frame["created"] = json!(opencode_util::now_ms());
        }
        frame
    }

    pub fn to_sse(&self, id: &str) -> String {
        format!("data: {}\n\n", self.to_value(id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn permission_events_use_ts_names_and_payloads() {
        assert_eq!(Event::PermissionAsked.name(), "permission.asked");
        assert_eq!(Event::PermissionReplied.name(), "permission.replied");
        assert_eq!(Event::SessionPermissions.name(), "session.permissions");
        let asked = permission_asked_event(json!({ "id": "per_1", "sessionID": "ses_1" }));
        assert_eq!(asked.r#type, Event::PermissionAsked);
        assert_eq!(asked.data["id"], "per_1");
        let replied = permission_replied_event("ses_1", "per_1", "reject");
        assert_eq!(replied.r#type, Event::PermissionReplied);
        assert_eq!(replied.data["reply"], "reject");
        assert_eq!(replied.data["requestID"], "per_1");
    }

    #[test]
    fn vocabulary_covers_ts_server_manifest() {
        // Every event type in the TS `Server` manifest (plus legacy file.edited)
        // is representable on the wire, with a stable, unique name.
        let expected = [
            "session.created", "session.agent.selected", "session.model.selected",
            "session.moved", "session.renamed", "session.metadata.updated",
            "session.permissions", "session.viewed", "session.archived",
            "session.unarchived", "session.usage.updated", "session.deleted",
            "session.forked", "session.inbox.delivered", "session.inbox.enqueued",
            "session.inbox.cancelled", "session.inbox.delivery.changed",
            "session.execution.started", "session.execution.succeeded",
            "session.execution.failed", "session.execution.interrupted",
            "session.instructions.updated", "session.synthetic", "session.skill.activated",
            "session.shell.started", "session.shell.ended", "session.step.started",
            "session.step.first-token", "session.step.streamed", "session.step.ended",
            "session.step.failed", "session.text.started", "session.text.delta",
            "session.text.ended", "session.reasoning.started", "session.reasoning.delta",
            "session.reasoning.ended", "session.tool.input.started",
            "session.tool.input.delta", "session.tool.input.ended", "session.tool.called",
            "session.tool.progress", "session.tool.success", "session.tool.failed",
            "session.retry.scheduled", "session.compaction.started",
            "session.compaction.delta", "session.compaction.ended",
            "session.compaction.failed", "session.revert.staged", "session.revert.cleared",
            "session.revert.committed", "location.shutdown", "models-dev.refreshed",
            "credential.updated", "credential.switched", "integration.updated",
            "provider.updated", "model.updated", "agent.updated", "filesystem.changed",
            "file.edited", "reference.updated", "permission.asked", "permission.replied",
            "plugin.updated", "project.updated", "worktree.updated", "worktree.resolved",
            "command.updated", "config.updated", "skill.updated", "pty.created",
            "pty.updated", "pty.exited", "pty.deleted", "persistent-pty.added",
            "persistent-pty.removed", "persistent-pty.updated", "shell.created",
            "shell.exited", "shell.deleted", "experimental.job.updated", "form.created",
            "form.replied", "form.cancelled", "websearch.updated",
            "experimental.push.updated", "artifact.updated", "session.status",
            "session.idle", "tui.prompt.append", "tui.command.execute", "tui.toast.show",
            "tui.session.select", "installation.updated", "installation.update-available",
            "vcs.branch.updated", "mcp.status.changed", "mcp.resources.changed",
            "experimental.mcp.event", "server.connected", "session.error",
            "session.updated",
        ];
        // serde round-trip proves every wire name is registered and unique.
        for name in expected {
            let decoded: Event = serde_json::from_value(json!(name))
                .unwrap_or_else(|error| panic!("missing event type {name}: {error}"));
            assert_eq!(decoded.name(), name);
            assert_eq!(serde_json::to_value(decoded).unwrap(), json!(name));
        }
    }

    #[test]
    fn new_event_payloads_match_ts_shapes() {
        assert_eq!(session_step_first_token_payload(), json!({
            "sessionID": "ses_1", "assistantMessageID": "msg_1",
        }));
        assert_eq!(reasoning_delta("ses_1", "msg_1", 1, "hmm").data, json!({
            "sessionID": "ses_1", "assistantMessageID": "msg_1", "ordinal": 1, "delta": "hmm",
        }));
        assert_eq!(tool_progress("ses_1", "msg_1", "call_1", json!({"shellID": "sh_1"})).data, json!({
            "sessionID": "ses_1", "assistantMessageID": "msg_1", "id": "call_1",
            "metadata": { "shellID": "sh_1" },
        }));
        assert_eq!(worktree_updated("prj_1").data, json!({ "projectID": "prj_1" }));
        assert_eq!(filesystem_changed("/tmp/a", "add").data, json!({ "file": "/tmp/a", "event": "add" }));
        assert_eq!(shell_exited("sh_1", Some(0.0), "exited").data, json!({
            "id": "sh_1", "exit": 0.0, "status": "exited",
        }));
    }

    fn session_step_first_token_payload() -> Value {
        step_first_token("ses_1", "msg_1").data
    }

    #[test]
    fn sse_envelope_has_created_except_connected() {
        let frame = text_delta("ses_1", "msg_1", 0, "hi").to_value("evt_1");
        assert_eq!(frame["type"], "session.text.delta");
        assert_eq!(frame["data"]["delta"], "hi");
        assert!(frame.get("created").is_some());

        let connected = server_connected().to_value("evt_2");
        assert_eq!(connected["data"], json!({}));
        assert!(connected.get("created").is_none());
        assert!(server_connected().to_sse("evt_3").starts_with("data: {"));
    }
}
