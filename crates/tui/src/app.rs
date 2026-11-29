//! Full-screen TUI app (`packages/tui/src/app.tsx`).
//! Testable through `ScriptedSource`; `run` uses crossterm for the real terminal.

use crate::catalog::{self, ModelPreference};
use crate::event::{key_name, Event, EventSource};
use crate::history::PromptHistory;
use crate::mini::Mini;
use crate::remote::{event_payload, Remote};
use crate::transcript;
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::sync::Arc;
use std::time::Instant;
use opencode_config::Config;
use opencode_core::event::{Event as CoreEvent, Payload};
use opencode_core::session::Session;
use opencode_plugin_abi::Registry;
use opencode_ui::buffer::{Buffer, Rect};
use opencode_ui::keymap::{Action, Keymap, LEADER};
use opencode_ui::style::Style;
use opencode_ui::theme::Theme;
use opencode_ui::widgets::{Dialog, DiffView, List, Markdown, StatusBar};
use opencode_ui::widget::Widget;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Normal,
    Sessions,
    Models,
    Help,
    Permission,
    Diff,
    Search,
    Mini,
    Mcp,
    Worktree,
    Subagents,
    Agents,
    Connect,
    Projects,
    ConfirmDelete,
}

type PromptOutcome = (
    opencode_core::Result<opencode_core::session::schema::Message>,
    Session,
);

type RemotePromptOutcome = std::result::Result<(), String>;

const PROVIDERS: &[&str] = &["anthropic", "openai", "gemini", "openrouter", "groq", "bedrock"];
const AGENTS: &[&str] = &["build", "plan", "general"];

pub struct App {
    pub session: Session,
    pub config: Config,
    pub registry: Registry,
    pub sessions: Vec<Session>,
    pub mode: Mode,
    pub input: String,
    pub cursor: usize,
    pub output: Vec<String>,
    pub status: String,
    pub quit: bool,
    pub history: PromptHistory,
    pub selection: usize,
    pub diff: String,
    pub search_query: String,
    pub theme: Theme,
    pub width: usize,
    pub height: usize,
    pub scroll: usize,
    pub permissions: Vec<(String, String)>,
    pub pending_permission: Option<String>,
    pub toasts: Vec<String>,
    pub prompt_rx: Option<tokio::sync::oneshot::Receiver<PromptOutcome>>,
    /// When set, all session/model/prompt operations go through the server.
    pub remote: Option<Remote>,
    remote_rx: Option<tokio::sync::mpsc::UnboundedReceiver<serde_json::Value>>,
    remote_prompt_rx: Option<tokio::sync::oneshot::Receiver<RemotePromptOutcome>>,
    /// Model preferences (recents/favorites/variants) from `model-preference.json`.
    pub preference: ModelPreference,
    /// Model and agent selected per session, mirroring TS `session.model` / agent.
    pub session_models: BTreeMap<String, String>,
    pub session_agents: BTreeMap<String, String>,
    /// Open session tabs, recent-first.
    pub tabs: Vec<String>,
    pub unread: BTreeMap<String, bool>,
    pub closed_tabs: Vec<String>,
    pub confirm_delete: Option<String>,
    pub mcp_disabled: BTreeSet<String>,
    pub worktrees: Vec<String>,
    pub child_sessions: Vec<String>,
    permission_details: Vec<String>,
    permission_feedback: String,
    auth_rx: Option<tokio::sync::oneshot::Receiver<Result<String, String>>>,
    busy: bool,
    stream_row: Option<usize>,
    stream_chunks: usize,
    tool_rows: BTreeMap<String, usize>,
    toast_until: Option<Instant>,
    leader_pending: bool,
    keymap: Keymap,
    bus_rx: Option<tokio::sync::broadcast::Receiver<Payload>>,
}

impl App {
    pub fn new(session: Session, config: Config, registry: Registry) -> Self {
        let theme = Theme::load(&config.theme);
        let preference = ModelPreference::load();
        let bus_rx = Some(session.bus.subscribe());
        let tabs = vec![session.info.id.clone()];
        let status = if config.model == "mock/mock" {
            "ready".to_owned()
        } else if std::env::var("OPENCODE_SERVER_URL").is_ok() {
            format!("connected to {}", std::env::var("OPENCODE_SERVER_URL").unwrap())
        } else if Self::has_credentials() {
            "ready".to_owned()
        } else {
            // TS first-run onboarding: point new users at the connect dialog.
            "connect a provider with /connect".to_owned()
        };
        let mut app = Self {
            session,
            config,
            registry,
            sessions: Vec::new(),
            mode: Mode::Normal,
            input: String::new(),
            cursor: 0,
            output: vec![
                "⌬ OpenCode (Rust)".to_owned(),
                "Type a prompt or /command and press Enter. Ctrl+P commands, Ctrl+B sessions, Ctrl+M models, Ctrl+H help.".to_owned(),
            ],
            status,
            quit: false,
            history: PromptHistory::load(),
            selection: 0,
            diff: String::new(),
            search_query: String::new(),
            theme,
            width: 80,
            height: 24,
            scroll: 0,
            permissions: Vec::new(),
            pending_permission: None,
            toasts: Vec::new(),
            prompt_rx: None,
            remote: None,
            remote_rx: None,
            remote_prompt_rx: None,
            preference,
            session_models: BTreeMap::new(),
            session_agents: BTreeMap::new(),
            tabs,
            unread: BTreeMap::new(),
            closed_tabs: Vec::new(),
            confirm_delete: None,
            mcp_disabled: BTreeSet::new(),
            worktrees: Vec::new(),
            child_sessions: Vec::new(),
            permission_details: Vec::new(),
            permission_feedback: String::new(),
            auth_rx: None,
            busy: false,
            stream_row: None,
            stream_chunks: 0,
            tool_rows: BTreeMap::new(),
            toast_until: None,
            leader_pending: false,
            keymap: Keymap::default(),
            bus_rx,
        };
        app.reload_keybindings();
        app
    }

    /// Build the TUI in server-backed mode: prompts, models and sessions are
    /// resolved over HTTP instead of through the in-process engine.
    pub fn new_remote(
        session: Session,
        config: Config,
        registry: Registry,
        endpoint: impl Into<String>,
    ) -> Self {
        Self::new_remote_with_auth(session, config, registry, endpoint, None)
    }

    /// Same as `new_remote`, with Basic credentials for a private server.
    pub fn new_remote_with_auth(
        session: Session,
        config: Config,
        registry: Registry,
        endpoint: impl Into<String>,
        auth: Option<(String, String)>,
    ) -> Self {
        let endpoint = endpoint.into();
        let status = format!("connected to {endpoint}");
        let mut app = Self::new(session, config, registry);
        app.remote = Some(Remote::with_auth(endpoint, auth));
        app.status = status;
        app
    }

    /// Subscribe to the server's SSE feed and forward TS events into the same
    /// renderer used by the local bus.
    pub async fn start_remote(&mut self) {
        let Some(remote) = self.remote.clone() else {
            return;
        };
        if self.remote_rx.is_some() {
            return;
        }
        let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
        self.remote_rx = Some(rx);
        match remote.event_stream().await {
            Ok(mut stream) => {
                tokio::spawn(async move {
                    while let Some(event) = stream.next().await {
                        match event {
                            Ok(frame) => {
                                if tx.send(frame).is_err() {
                                    break;
                                }
                            }
                            Err(error) => {
                                let _ = tx.send(serde_json::json!({
                                    "type": "session.error",
                                    "data": { "error": { "message": error.to_string() } },
                                }));
                                break;
                            }
                        }
                    }
                });
            }
            Err(error) => self.push_toast(format!("server event stream: {error}")),
        }
    }

    fn has_credentials() -> bool {
        let env = ["ANTHROPIC_API_KEY", "OPENAI_API_KEY", "GEMINI_API_KEY", "OPENROUTER_API_KEY"]
            .iter()
            .any(|name| std::env::var(name).map(|value| !value.is_empty()).unwrap_or(false));
        env || !opencode_core::credential::Service::default().list().is_empty()
    }

    /// Read `keybinds.<name>` from the config file and apply TS-style overrides.
    fn reload_keybindings(&mut self) {
        let overrides = config_json()
            .get("keybinds")
            .and_then(|value| value.as_object())
            .map(|object| {
                object
                    .iter()
                    .filter_map(|(name, value)| {
                        let key = match value {
                            serde_json::Value::String(text) => text.clone(),
                            serde_json::Value::Array(items) => items
                                .iter()
                                .filter_map(|item| item.as_str())
                                .collect::<Vec<_>>()
                                .join(","),
                            serde_json::Value::Bool(false) => "none".to_owned(),
                            _ => return None,
                        };
                        Some((name.clone(), key))
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        self.keymap.apply_overrides(&overrides);
    }

    /// The model in effect for the current session (session-scoped override wins).
    pub fn active_model(&self) -> String {
        self.session_models
            .get(&self.session.info.id)
            .cloned()
            .unwrap_or_else(|| self.config.model.clone())
    }

    fn config_with_active_model(&self) -> Config {
        let mut config = self.config.clone();
        config.model = self.active_model();
        config
    }

    fn active_agent(&self) -> String {
        self.session_agents
            .get(&self.session.info.id)
            .cloned()
            .unwrap_or_else(|| "build".to_owned())
    }

    fn selection_max(&self) -> usize {
        let len = match self.mode {
            Mode::Sessions => self.session_labels().len(),
            Mode::Models => self.model_labels().len(),
            Mode::Mcp => self.mcp_labels().len(),
            Mode::Worktree => self.worktrees.len(),
            Mode::Subagents => self.subagent_labels().len(),
            Mode::Agents => AGENTS.len(),
            Mode::Connect => PROVIDERS.len(),
            Mode::Projects => self.project_labels().len(),
            _ => usize::MAX,
        };
        len.saturating_sub(1)
    }

    pub fn session_labels(&self) -> Vec<String> {
        self.sessions
            .iter()
            .map(|session| {
                let marker = if self.unread.get(&session.info.id).copied().unwrap_or(false) {
                    "* "
                } else {
                    "  "
                };
                format!("{}{}  {}", marker, session.info.id, session.info.title)
            })
            .collect()
    }

    pub fn model_labels(&self) -> Vec<String> {
        catalog::dialog_labels(&self.preference, &self.search_query)
    }

    /// Accept both TS `mcp.servers.<name>` and the older flat `mcp.<name>`.
    fn mcp_map(&self) -> BTreeMap<String, serde_json::Value> {
        if let Some(servers) = self.config.mcp.get("servers").and_then(|value| value.as_object()) {
            return servers.iter().map(|(key, value)| (key.clone(), value.clone())).collect();
        }
        self.config.mcp.clone()
    }

    fn set_mcp_map(&mut self, servers: BTreeMap<String, serde_json::Value>) {
        if self.config.mcp.contains_key("servers") {
            self.config.mcp.insert("servers".to_owned(), serde_json::to_value(&servers).unwrap_or_default());
        } else {
            self.config.mcp = servers;
        }
        save_mcp(&self.config.mcp);
    }

    fn mcp_labels(&self) -> Vec<String> {
        let mut labels = Vec::new();
        for (name, value) in self.mcp_map() {
            let marker = if self.mcp_disabled.contains(&name) { "○" } else { "●" };
            let kind = value
                .get("type")
                .and_then(|v| v.as_str())
                .unwrap_or_else(|| value.get("command").and_then(|v| v.as_str()).unwrap_or("local"));
            labels.push(format!("{marker} {name}  {kind}"));
        }
        labels
    }

    fn subagent_labels(&self) -> Vec<String> {
        let mut labels = vec![format!("● {}", self.active_agent())];
        labels.extend(AGENTS.iter().map(|agent| format!("  {agent}")));
        for id in &self.child_sessions {
            labels.push(format!("  ↳ {id}"));
        }
        labels
    }

    fn project_labels(&self) -> Vec<String> {
        let mut directories = BTreeSet::new();
        directories.insert(self.session.info.location.directory.clone());
        if let Ok(database) = opencode_core::database::Database::open(&opencode_core::database::Database::default_path()) {
            for session in database.list_sessions().unwrap_or_default() {
                directories.insert(session.location.directory);
            }
        }
        directories.into_iter().collect()
    }

    fn refresh_worktrees(&mut self) {
        let output = std::process::Command::new("git")
            .args(["worktree", "list", "--porcelain"])
            .current_dir(self.session.info.directory())
            .output();
        self.worktrees = output
            .ok()
            .filter(|output| output.status.success())
            .and_then(|output| String::from_utf8(output.stdout).ok())
            .map(|text| {
                text.lines()
                    .filter_map(|line| line.strip_prefix("worktree "))
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        if self.worktrees.is_empty() {
            self.worktrees.push(self.session.info.location.directory.clone());
        }
    }

    fn refresh_children(&mut self) {
        let id = self.session.info.id.clone();
        self.child_sessions = opencode_core::database::Database::open(
            &opencode_core::database::Database::default_path(),
        )
        .ok()
        .and_then(|database| database.list_sessions().ok())
        .map(|sessions| {
            sessions
                .into_iter()
                .filter(|session| session.parent_id.as_deref() == Some(id.as_str()))
                .map(|session| session.id)
                .collect()
        })
        .unwrap_or_default();
    }

    fn insert_char(&mut self, ch: char) {
        self.input.insert(self.cursor, ch);
        self.cursor += ch.len_utf8();
    }

    fn delete_before(&mut self) {
        if self.cursor > 0 {
            let start = self.input[..self.cursor]
                .char_indices()
                .next_back()
                .map(|(index, _)| index)
                .unwrap_or(0);
            self.input.remove(start);
            self.cursor = start;
        }
    }

    fn delete_after(&mut self) {
        if self.cursor >= self.input.len() {
            return;
        }
        // Always land on a char boundary, even if the cursor came from a mouse
        // click or a scripted event.
        let next = self.input[self.cursor..]
            .char_indices()
            .nth(1)
            .map(|(offset, _)| self.cursor + offset)
            .unwrap_or(self.input.len());
        self.input.drain(self.cursor..next);
    }

    fn word_boundary(&self, forward: bool) -> usize {
        let bytes = self.input.as_bytes();
        let mut index = self.cursor;
        if forward {
            while index > 0 && index < bytes.len() && !bytes[index].is_ascii_whitespace() {
                index += 1;
            }
            while index < bytes.len() && bytes[index].is_ascii_whitespace() {
                index += 1;
            }
        } else {
            while index > 0 && bytes[index - 1].is_ascii_whitespace() {
                index -= 1;
            }
            while index > 0 && !bytes[index - 1].is_ascii_whitespace() {
                index -= 1;
            }
        }
        self.input
            .floor_char_boundary(index.min(self.input.len()))
    }

    fn push_toast(&mut self, message: impl Into<String>) {
        let message = crate::sync::Toast::one_line(&message.into());
        self.status = message.clone();
        self.toasts.push(message);
        if self.toasts.len() > 3 {
            self.toasts.remove(0);
        }
        self.toast_until = Some(Instant::now() + std::time::Duration::from_secs(6));
    }

    /// Submit the input through the real session engine without blocking the UI loop.
    pub async fn submit(&mut self) {
        let prompt = self.input.trim().to_owned();
        if prompt.is_empty() {
            return;
        }
        self.input.clear();
        self.cursor = 0;
        // TS dispatches slash commands before creating a user message.
        if let Some(command) = crate::commands::resolve(&prompt) {
            self.execute_command(command).await;
            return;
        }
        if self.mode == Mode::Search {
            self.search_query = prompt.clone();
            self.mode = Mode::Normal;
            self.status = format!("search: {prompt}");
            return;
        }
        self.output.push(format!("> {prompt}"));
        self.history.push(&prompt);
        self.status = "thinking".to_owned();
        self.busy = true;
        self.stream_row = None;
        self.stream_chunks = 0;
        self.tool_rows.clear();

        if let Some(remote) = self.remote.clone() {
            let id = self.session.info.id.clone();
            let (sender, receiver) = tokio::sync::oneshot::channel();
            tokio::spawn(async move {
                let result = remote.prompt(&id, &prompt).await;
                let _ = sender.send(result);
            });
            self.remote_prompt_rx = Some(receiver);
            return;
        }

        let mut session = self.session.clone();
        let config = self.config_with_active_model();
        let registry = self.registry.clone();
        let agent = self.active_agent();
        let (sender, receiver) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let result = session
                .prompt_with_agent(&agent, &prompt, None, &config, &registry, None)
                .await;
            let _ = sender.send((result, session));
        });
        self.prompt_rx = Some(receiver);
    }

    /// Dispatch a resolved slash command without sending it to the model.
    async fn execute_command(&mut self, command: crate::commands::Command) {
        use crate::commands::Command;
        match command {
            Command::Help => {
                self.output.extend(crate::commands::HELP.iter().map(|line| (*line).to_owned()));
                self.mode = Mode::Help;
                self.status = "ready".to_owned();
            }
            Command::Exit => self.quit = true,
            Command::Sessions => self.open_sessions().await,
            Command::Models => self.open_models(),
            Command::Mcp => {
                self.mode = Mode::Mcp;
                self.selection = 0;
                self.status = "ready".to_owned();
            }
            Command::New | Command::Clear => {
                let config = self.config.clone();
                let auto = self.session.permission.auto;
                let directory = std::path::PathBuf::from(&self.session.info.location.directory);
                if let Some(remote) = self.remote.clone() {
                    let body = serde_json::json!({
                        "location": { "directory": directory.to_string_lossy() },
                        "agent": self.active_agent(),
                        "model": self.active_model(),
                    });
                    match remote.create_session(body).await {
                        Ok(info) => {
                            self.session = Remote::session_from_info(info, &config, auto);
                            self.session_models.clear();
                            self.session_agents.clear();
                        }
                        Err(error) => {
                            self.push_toast(format!("new session failed: {error}"));
                            return;
                        }
                    }
                } else {
                    self.session = Session::create_with(&directory, &config, auto);
                }
                self.resubscribe();
                self.tabs.retain(|id| id != &self.session.info.id);
                self.tabs.insert(0, self.session.info.id.clone());
                self.output = vec![
                    "⌬ OpenCode (Rust)".to_owned(),
                    format!("new session: {}", self.session.info.id),
                ];
                self.status = "ready".to_owned();
                self.mode = Mode::Normal;
            }
            Command::Rename(name) if !name.is_empty() => {
                if let Some(remote) = self.remote.clone() {
                    let id = self.session.info.id.clone();
                    match remote.rename(&id, &name).await {
                        Ok(()) => {
                            self.session.info.title = name.clone();
                            self.session.info.title_fixed = Some(true);
                            self.output.push(format!("session renamed: {name}"));
                            self.status = "ready".to_owned();
                        }
                        Err(error) => self.push_toast(format!("rename failed: {error}")),
                    }
                } else {
                    self.session.update_title(name);
                    self.persist_session();
                    self.output.push(format!("session renamed: {}", self.session.info.title));
                    self.status = "ready".to_owned();
                }
            }
            Command::Rename(_) => self.status = "usage: /rename <name>".to_owned(),
            Command::Open => {
                self.mode = Mode::Projects;
                self.selection = 0;
                self.status = "projects".to_owned();
            }
            Command::Agents => {
                self.mode = Mode::Agents;
                self.selection = 0;
                self.status = "agents".to_owned();
            }
            Command::Usage => {
                let tokens = self.session.info.tokens;
                self.output.push(format!(
                    "usage: {} input / {} output / {} reasoning tokens",
                    tokens.input, tokens.output, tokens.reasoning
                ));
                self.status = "ready".to_owned();
            }
            Command::Variants => {
                let model = self.active_model();
                if let Some(variant) = self.preference.cycle_variant(&model, &["low".into(), "medium".into(), "high".into()]) {
                    self.push_toast(format!("variant: {variant}"));
                } else {
                    self.push_toast("variant: default");
                }
            }
            Command::Speed => {
                let model = self.active_model();
                let current = self.preference.speed.get(&model).cloned();
                let next = match current.as_deref() {
                    None => Some("fast"),
                    Some("fast") => None,
                    _ => Some("fast"),
                };
                match next {
                    Some(speed) => {
                        self.preference.speed.insert(model, speed.to_owned());
                        self.preference.save();
                        self.push_toast(format!("speed: {speed}"));
                    }
                    None => {
                        self.preference.speed.remove(&model);
                        self.preference.save();
                        self.push_toast("speed: standard");
                    }
                }
            }
            Command::Connect => {
                self.mode = Mode::Connect;
                self.selection = 0;
                self.status = "connect: choose a provider".to_owned();
            }
            Command::Highlights => {
                self.push_toast("highlights: syntax coloring enabled");
            }
            Command::Settings => {
                let count = self.keymap.bindings.len();
                self.output.push(format!("settings: model {}, {} keybindings", self.active_model(), count));
                self.status = "ready".to_owned();
            }
            Command::Status => {
                self.output.push(format!(
                    "status: {} │ {} │ {} messages",
                    self.session.info.id,
                    self.active_model(),
                    self.session.messages.len()
                ));
                self.status = "ready".to_owned();
            }
            Command::Update => self.push_toast(format!("opencode v{} is running", opencode_core::event::SERVER_VERSION)),
            Command::Pair => self.push_toast("pairing code: use /connect to authorize a device"),
            Command::Restart => self.push_toast("restart is not available in the in-process TUI"),
            Command::Reload => {
                self.config = Config::load(std::path::Path::new(&self.session.info.location.directory));
                self.theme = Theme::load(&self.config.theme);
                self.reload_keybindings();
                self.push_toast("reloaded configuration and keybindings");
            }
            Command::Debug => {
                let path = opencode_util::paths::data_dir();
                self.output.push(format!("debug: data {}", path.display()));
                self.status = "ready".to_owned();
            }
            Command::Themes => self.cycle_theme(),
            Command::Timeline => {
                for (index, message) in self.session.messages.iter().enumerate() {
                    self.output.push(format!("#{index} {} {}", message.id(), message.time().created));
                }
                self.status = "ready".to_owned();
            }
            Command::Find => {
                self.mode = Mode::Search;
                self.input.clear();
                self.cursor = 0;
                self.search_query.clear();
            }
            Command::Fork => {
                if let Some(remote) = self.remote.clone() {
                    let id = self.session.info.id.clone();
                    let auto = self.session.permission.auto;
                    let config = self.config.clone();
                    match remote.fork(&id).await {
                        Ok(info) => {
                            self.session = Remote::session_from_info(info, &config, auto);
                            self.resubscribe();
                            self.push_toast(format!("forked session: {}", self.session.info.id));
                        }
                        Err(error) => self.push_toast(format!("fork failed: {error}")),
                    }
                    return;
                }
                let source = self.session.clone();
                let directory = std::path::PathBuf::from(&source.info.location.directory);
                let mut forked = Session::create_with(&directory, &self.config, source.permission.auto);
                forked.info.parent_id = Some(source.info.id.clone());
                forked.info.title = source.info.title.clone();
                forked.messages = source.messages.clone();
                self.session = forked;
                self.resubscribe();
                self.persist_session();
                self.push_toast(format!("forked session: {}", self.session.info.id));
            }
            Command::Compact => {
                self.push_toast("compacted transcript view");
                self.scroll = self.output.len().saturating_sub(self.height.saturating_sub(4));
            }
            Command::Undo => {
                let removed = opencode_core::session::revert::to_message(&mut self.session, 1);
                self.rebuild_transcript();
                self.push_toast(format!("undone {removed} messages"));
            }
            Command::Redo => self.push_toast("redo is not available in the native session engine"),
            Command::Copy => {
                let text = transcript::rows(&self.session.messages).join("\n");
                let _ = crate::clipboard::copy(&text);
                self.push_toast("transcript copied to clipboard");
            }
            Command::Export => {
                let path = std::path::PathBuf::from(format!("{}.jsonl", self.session.info.id));
                let text = transcript::rows(&self.session.messages).join("\n");
                if std::fs::write(&path, text).is_ok() {
                    self.push_toast(format!("exported {}", path.display()));
                } else {
                    self.push_toast("export failed");
                }
            }
        }
    }

    fn resubscribe(&mut self) {
        self.bus_rx = Some(self.session.bus.subscribe());
        self.stream_row = None;
        self.tool_rows.clear();
        self.pending_permission = None;
        self.permission_details.clear();
    }

    fn persist_session(&mut self) {
        if let Ok(database) = opencode_core::database::Database::open(
            &opencode_core::database::Database::default_path(),
        ) {
            let _ = self.session.persist(&database);
        }
    }

    fn rebuild_transcript(&mut self) {
        self.output = transcript::rows(&self.session.messages);
        self.scroll = self.output.len().saturating_sub(self.height.saturating_sub(4));
    }

    async fn open_sessions(&mut self) {
        let config = self.config.clone();
        let auto = self.session.permission.auto;
        if let Some(remote) = self.remote.clone() {
            match remote.list_sessions().await {
                Ok(infos) => {
                    self.sessions = infos
                        .into_iter()
                        .map(|info| Remote::session_from_info(info, &config, auto))
                        .collect();
                }
                Err(error) => self.push_toast(format!("session list failed: {error}")),
            }
            self.mode = Mode::Sessions;
            self.selection = 0;
            self.status = "ready".to_owned();
            return;
        }
        if let Ok(database) = opencode_core::database::Database::open(
            &opencode_core::database::Database::default_path(),
        ) {
            self.sessions = database
                .list_sessions()
                .unwrap_or_default()
                .into_iter()
                .filter_map(|info| Session::restore_with(&database, &info.id, &config, auto).ok())
                .collect();
        }
        self.mode = Mode::Sessions;
        self.selection = 0;
        self.status = "ready".to_owned();
    }

    fn open_models(&mut self) {
        self.mode = Mode::Models;
        self.search_query.clear();
        self.input.clear();
        self.cursor = 0;
        let active = self.active_model();
        self.selection = self
            .model_labels()
            .iter()
            .position(|model| catalog::key_from_label(model) == active)
            .unwrap_or(0);
    }

    fn switch_session(&mut self, session: Session) {
        self.session = session;
        self.resubscribe();
        self.rebuild_transcript();
        let id = self.session.info.id.clone();
        self.tabs.retain(|tab| tab != &id);
        self.tabs.insert(0, id.clone());
        self.unread.remove(&id);
        self.refresh_children();
        self.mode = Mode::Normal;
        self.status = format!("switched to {id}");
    }

    async fn restore_tab(&mut self, id: &str) {
        let config = self.config.clone();
        let auto = self.session.permission.auto;
        if let Some(remote) = self.remote.clone() {
            match remote.get_session(id).await {
                Ok(info) => {
                    let mut session = Remote::session_from_info(info, &config, auto);
                    if let Ok(messages) = remote.messages(id).await {
                        session.messages = messages;
                    }
                    self.switch_session(session);
                }
                Err(error) => self.push_toast(format!("session {id}: {error}")),
            }
            return;
        }
        if let Ok(database) = opencode_core::database::Database::open(
            &opencode_core::database::Database::default_path(),
        ) {
            if let Ok(session) = Session::restore_with(&database, id, &config, auto) {
                self.switch_session(session);
            }
        }
    }

    async fn select_tab(&mut self, delta: isize) {
        if self.tabs.len() < 2 {
            self.push_toast("no other open sessions");
            return;
        }
        let current = self
            .tabs
            .iter()
            .position(|id| id == &self.session.info.id)
            .unwrap_or(0) as isize;
        let next = (current + delta).rem_euclid(self.tabs.len() as isize) as usize;
        let id = self.tabs[next].clone();
        self.restore_tab(&id).await;
    }

    async fn delete_session(&mut self, id: &str) {
        if let Some(remote) = self.remote.clone() {
            if let Err(error) = remote.delete(id).await {
                self.push_toast(format!("delete failed: {error}"));
                return;
            }
        } else if let Ok(database) = opencode_core::database::Database::open(
            &opencode_core::database::Database::default_path(),
        ) {
            let _ = database.delete_session(id);
        }
        self.tabs.retain(|tab| tab != id);
        self.closed_tabs.push(id.to_owned());
        self.sessions.retain(|session| session.info.id != id);
        self.unread.remove(id);
        if self.session.info.id == id {
            let next = self.tabs.first().cloned();
            match next {
                Some(next) => self.restore_tab(&next).await,
                None => {
                    if self.remote.is_some() {
                        self.execute_command(crate::commands::Command::New).await;
                        self.tabs = vec![self.session.info.id.clone()];
                    } else {
                        let directory = std::path::PathBuf::from(&self.session.info.location.directory);
                        self.session = Session::create_with(&directory, &self.config, self.session.permission.auto);
                        self.resubscribe();
                        self.tabs = vec![self.session.info.id.clone()];
                        self.rebuild_transcript();
                        self.mode = Mode::Normal;
                    }
                }
            }
        }
        self.push_toast(format!("deleted {id}"));
    }

    fn cycle_theme(&mut self) {
        let names = opencode_ui::theme::Theme::names();
        let current = names.iter().position(|name| *name == self.config.theme).unwrap_or(0);
        let next = names[(current + 1) % names.len()];
        self.config.theme = next.to_owned();
        self.theme = opencode_ui::theme::Theme::load(next);
        self.status = format!("theme: {next}");
    }

    fn begin_login(&mut self) {
        let provider = PROVIDERS[self.selection.min(PROVIDERS.len() - 1)];
        let credentials = opencode_core::credential::Service::default().chain();
        let service = Arc::new(opencode_core::oauth::device::Service::new(Arc::new(credentials)));
        let code = service.authorize(provider);
        self.output.push(format!("open {}", code.verification_uri));
        self.output.push(format!("code: {}", code.user_code));
        self.status = format!("waiting for {provider} authorization…");
        let (sender, receiver) = tokio::sync::oneshot::channel();
        self.auth_rx = Some(receiver);
        tokio::spawn(async move {
            let result = service
                .wait(&code.device_code, std::time::Duration::from_secs(90))
                .await
                .map(|_| provider.to_owned())
                .map_err(|error| error.to_string());
            let _ = sender.send(result);
        });
    }

    fn poll_auth(&mut self) {
        let outcome = match &mut self.auth_rx {
            Some(rx) => match rx.try_recv() {
                Ok(result) => Some(result),
                Err(tokio::sync::oneshot::error::TryRecvError::Empty) => None,
                Err(tokio::sync::oneshot::error::TryRecvError::Closed) => {
                    self.auth_rx = None;
                    None
                }
            },
            None => None,
        };
        if let Some(result) = outcome {
            self.auth_rx = None;
            match result {
                Ok(provider) => {
                    let _ = std::fs::write(
                        opencode_util::paths::state_dir().join("auth-active.json"),
                        format!("\"{provider}\""),
                    );
                    self.push_toast(format!("logged in to {provider}"));
                }
                Err(error) => self.push_toast(format!("login pending: {error}")),
            }
        }
    }

    /// Drain server events and the completion of a remote prompt.
    async fn poll_remote(&mut self) {
        let mut frames = Vec::new();
        if let Some(rx) = &mut self.remote_rx {
            loop {
                match rx.try_recv() {
                    Ok(frame) => frames.push(frame),
                    Err(tokio::sync::mpsc::error::TryRecvError::Empty) => break,
                    Err(tokio::sync::mpsc::error::TryRecvError::Disconnected) => {
                        self.remote_rx = None;
                        break;
                    }
                }
            }
        }
        for frame in frames {
            if let Some(payload) = event_payload(&frame) {
                self.apply_bus_event(payload);
            }
        }

        let outcome = match &mut self.remote_prompt_rx {
            Some(receiver) => match receiver.try_recv() {
                Ok(outcome) => Some(outcome),
                Err(tokio::sync::oneshot::error::TryRecvError::Empty) => None,
                Err(tokio::sync::oneshot::error::TryRecvError::Closed) => {
                    self.remote_prompt_rx = None;
                    None
                }
            },
            None => None,
        };
        if let Some(result) = outcome {
            self.remote_prompt_rx = None;
            self.busy = false;
            self.stream_row = None;
            let remote = self.remote.clone();
            let id = self.session.info.id.clone();
            match result {
                Ok(()) => {
                    // Without SSE deltas, load the completed transcript so the
                    // answer still appears in the terminal.
                    if self.stream_chunks == 0 {
                        if let Some(remote) = remote {
                            if let Ok(messages) = remote.messages(&id).await {
                                self.session.messages = messages;
                                self.rebuild_transcript();
                            }
                        }
                    }
                    self.status = "ready".to_owned();
                }
                Err(error) => self.push_toast(format!("error: {error}")),
            }
            self.scroll = self.output.len().saturating_sub(self.height.saturating_sub(4));
        }
    }

    async fn poll_prompt(&mut self) {
        let outcome = match &mut self.prompt_rx {
            Some(receiver) => match receiver.try_recv() {
                Ok(outcome) => Some(outcome),
                Err(tokio::sync::oneshot::error::TryRecvError::Empty) => None,
                Err(tokio::sync::oneshot::error::TryRecvError::Closed) => {
                    self.prompt_rx = None;
                    None
                }
            },
            None => None,
        };
        if let Some((result, session)) = outcome {
            self.prompt_rx = None;
            self.session = session;
            self.busy = false;
            self.stream_row = None;
            self.persist_session();
            let id = self.session.info.id.clone();
            self.tabs.retain(|tab| tab != &id);
            self.tabs.insert(0, id);
            match result {
                Ok(message) => {
                    if self.stream_chunks == 0 {
                        for line in message.text().lines() {
                            self.output.push(line.to_owned());
                        }
                    }
                    self.status = "ready".to_owned();
                }
                Err(error) => self.push_toast(format!("error: {error}")),
            }
            self.refresh_children();
            self.scroll = self.output.len().saturating_sub(self.height.saturating_sub(4));
        }
        tokio::task::yield_now().await;
    }

    fn apply_bus_event(&mut self, payload: Payload) {
        let data = payload.data;
        let str_field = |name: &str| -> String {
            data.get(name).and_then(|value| value.as_str()).unwrap_or("").to_owned()
        };
        match payload.r#type {
            CoreEvent::SessionPermissions | CoreEvent::PermissionAsked => {
                if let Some(id) = data.get("id").and_then(|value| value.as_str()) {
                    self.pending_permission = Some(id.to_owned());
                }
                self.permission_details.clear();
                if let Some(action) = data.get("action").and_then(|value| value.as_str()) {
                    self.permission_details.push(format!("action: {action}"));
                }
                if let Some(resources) = data.get("resources").and_then(|value| value.as_array()) {
                    for resource in resources.iter().filter_map(|value| value.as_str()) {
                        self.permission_details.push(format!("resource: {resource}"));
                    }
                }
                self.permission_feedback.clear();
                self.mode = Mode::Permission;
            }
            CoreEvent::SessionTextStarted => {
                self.output.push("◌".to_owned());
                self.stream_row = Some(self.output.len() - 1);
                self.stream_chunks = 0;
                self.status = "writing".to_owned();
            }
            CoreEvent::SessionTextDelta => {
                let delta = str_field("delta");
                if let Some(index) = self.stream_row {
                    if let Some(row) = self.output.get_mut(index) {
                        row.push_str(&delta);
                    }
                } else {
                    self.output.push(delta);
                    self.stream_row = Some(self.output.len() - 1);
                }
                self.stream_chunks += 1;
            }
            CoreEvent::SessionToolInputStarted => {
                let id = str_field("id");
                let name = str_field("name");
                self.output.push(format!("⋯ {name}"));
                self.tool_rows.insert(id, self.output.len() - 1);
                self.status = format!("tool: {name}");
            }
            CoreEvent::SessionToolCalled => {
                let id = str_field("id");
                let input = data.get("input").cloned().unwrap_or(serde_json::Value::Null);
                let detail = serde_json::to_string(&input).unwrap_or_default();
                if let Some(index) = self.tool_rows.get(&id) {
                    if let Some(row) = self.output.get_mut(*index) {
                        *row = format!("● {}", row.trim_start_matches("⋯ "));
                        if !detail.is_empty() {
                            row.push_str(&format!("  {}", detail.chars().take(160).collect::<String>()));
                        }
                    }
                }
            }
            CoreEvent::SessionToolSuccess => {
                let id = str_field("id");
                let content = data.get("content").cloned().unwrap_or(serde_json::Value::Null);
                let result = content
                    .get(0)
                    .and_then(|value| value.get("text"))
                    .and_then(|value| value.as_str())
                    .unwrap_or("")
                    .chars()
                    .take(160)
                    .collect::<String>();
                if let Some(index) = self.tool_rows.get(&id).copied() {
                    if let Some(row) = self.output.get_mut(index) {
                        *row = format!("✔ {}", row.trim_start_matches("⋯ ").trim_start_matches("● "));
                        if !result.is_empty() {
                            row.push_str(&format!("  {result}"));
                        }
                    }
                }
            }
            CoreEvent::SessionToolFailed => {
                let id = str_field("id");
                let error = data
                    .get("error")
                    .and_then(|value| value.get("message"))
                    .and_then(|value| value.as_str())
                    .unwrap_or("tool failed")
                    .to_owned();
                if let Some(index) = self.tool_rows.get(&id).copied() {
                    if let Some(row) = self.output.get_mut(index) {
                        *row = format!("✖ {}  {error}", row.trim_start_matches("⋯ ").trim_start_matches("● "));
                    }
                }
                self.push_toast(error);
            }
            CoreEvent::SessionError | CoreEvent::SessionExecutionFailed | CoreEvent::SessionStepFailed => {
                let message = data
                    .get("error")
                    .and_then(|value| value.get("data"))
                    .and_then(|value| value.get("message"))
                    .and_then(|value| value.as_str())
                    .unwrap_or("session error")
                    .to_owned();
                self.push_toast(message);
            }
            CoreEvent::PermissionReplied => {
                self.pending_permission = None;
                self.permission_details.clear();
                if self.mode == Mode::Permission {
                    self.mode = Mode::Normal;
                }
            }
            CoreEvent::SessionExecutionSucceeded => self.status = "ready".to_owned(),
            CoreEvent::SessionExecutionStarted => self.status = "thinking".to_owned(),
            CoreEvent::SessionRenamed => {
                let title = str_field("title");
                if !title.is_empty() {
                    self.session.info.title = title;
                }
            }
            CoreEvent::SessionDeleted => {
                let id = str_field("info");
                self.tabs.retain(|tab| tab != &id);
            }
            _ => {}
        }
    }

    fn drain_events(&mut self) {
        let mut events = Vec::new();
        if let Some(rx) = &mut self.bus_rx {
            loop {
                match rx.try_recv() {
                    Ok(payload) => events.push(payload),
                    Err(tokio::sync::broadcast::error::TryRecvError::Empty)
                    | Err(tokio::sync::broadcast::error::TryRecvError::Lagged(_)) => break,
                    Err(tokio::sync::broadcast::error::TryRecvError::Closed) => {
                        self.bus_rx = None;
                        break;
                    }
                }
            }
        }
        for payload in events {
            self.apply_bus_event(payload);
        }
    }

    pub async fn handle_event(&mut self, event: Event) {
        self.drain_events();
        if matches!(event, Event::Tick) {
            self.poll_remote().await;
            self.poll_prompt().await;
            self.poll_auth();
            self.drain_events();
            if self.toast_until.is_some_and(|until| Instant::now() > until) {
                self.toasts.clear();
                self.toast_until = None;
            }
            return;
        }
        match event {
            Event::Tick => {}
            Event::Resize(width, height) => {
                self.width = width.max(20);
                self.height = height.max(6);
            }
            Event::Mouse { y, action, .. } => match action.as_str() {
                "wheelup" => {
                    self.scroll = self.scroll.saturating_sub(1);
                }
                "wheeldown" | "down" => {
                    if action == "wheeldown" {
                        self.scroll += 1;
                    } else if self.mode != Mode::Normal {
                        self.selection = y.saturating_sub(2);
                    }
                }
                _ => {}
            },
            Event::Key(key) => {
                if self.leader_pending {
                    self.leader_pending = false;
                    let action = self.keymap.bind_leader(&key);
                    self.handle_action(action).await;
                    return;
                }
                if key == LEADER {
                    self.leader_pending = true;
                    self.status = format!("leader ({LEADER})…");
                    return;
                }
                // TS clears the prompt with Ctrl+C before quitting.
                if key == "ctrl+c" && !self.input.is_empty() {
                    self.input.clear();
                    self.cursor = 0;
                    self.status = "cleared".to_owned();
                    return;
                }
                let action = self.keymap.bind(&key);
                self.handle_action(action).await;
            }
            Event::Char(ch) => {
                if self.mode == Mode::Permission {
                    self.handle_permission_char(ch).await;
                } else if self.mode == Mode::Worktree && self.input.is_empty() && (ch == 'm' || ch == 'M') {
                    self.move_session_to_worktree(self.selection);
                } else if self.mode == Mode::ConfirmDelete {
                    if ch == 'y' || ch == 'Y' {
                        let id = self.confirm_delete.take().unwrap_or_default();
                        self.mode = Mode::Normal;
                        self.delete_session(&id).await;
                    } else if ch == 'n' || ch == 'N' || ch == '\u{1b}' {
                        self.confirm_delete = None;
                        self.mode = Mode::Sessions;
                        self.status = "canceled".to_owned();
                    }
                } else {
                    self.insert_char(ch);
                    if matches!(self.mode, Mode::Search | Mode::Models) {
                        self.search_query = self.input.clone();
                    }
                }
            }
        }
    }

    async fn handle_permission_char(&mut self, ch: char) {
        use opencode_core::permission::Reply;
        let session_id = self.session.info.id.clone();
        let Some(id) = self.pending_permission.clone() else {
            self.status = format!("feedback: {}", self.permission_feedback);
            self.permission_feedback.push(ch);
            return;
        };
        let reply = match ch {
            '1' => Reply::Once,
            '2' => Reply::Always,
            '3' => Reply::Reject,
            _ => {
                self.permission_feedback.push(ch);
                return;
            }
        };
        let decision = match reply {
            Reply::Once => "once",
            Reply::Always => "always",
            Reply::Reject => "reject",
        };
        let accepted = if let Some(remote) = self.remote.clone() {
            remote.reply_permission(&session_id, &id, decision).await.is_ok()
        } else {
            self.session.permission.respond_request(&session_id, &id, reply)
        };
        self.pending_permission = None;
        self.permission_details.clear();
        self.mode = Mode::Normal;
        self.status = if accepted {
            format!("permission {id}: {}", match reply {
                Reply::Once => "once",
                Reply::Always => "always",
                Reply::Reject => "reject",
            })
        } else {
            "permission already resolved".to_owned()
        };
    }

    async fn handle_action(&mut self, action: Action) {
        match action {
            Action::Quit => self.quit = true,
            Action::Palette => {
                self.mode = Mode::Help;
                self.output.extend(crate::commands::HELP.iter().map(|line| (*line).to_owned()));
                self.status = "commands (type / to dispatch)".to_owned();
            }
            Action::Close | Action::Tab | Action::MouseClick => {
                if self.mode == Mode::Permission {
                    if let Some(id) = self.pending_permission.take() {
                        if let Some(remote) = self.remote.clone() {
                            let session_id = self.session.info.id.clone();
                            let _ = remote.reply_permission(&session_id, &id, "reject").await;
                        } else {
                            self.session.permission.respond(&id, false);
                        }
                    }
                }
                if self.mode == Mode::ConfirmDelete {
                    self.confirm_delete = None;
                    self.mode = Mode::Sessions;
                } else {
                    self.mode = Mode::Normal;
                }
            }
            Action::ClearInput => {
                self.input.clear();
                self.cursor = 0;
                self.status = "cleared".to_owned();
            }
            Action::Interrupt => {
                if self.busy {
                    if let Some(remote) = self.remote.clone() {
                        let id = self.session.info.id.clone();
                        if let Err(error) = remote.interrupt(&id).await {
                            self.push_toast(format!("interrupt failed: {error}"));
                        }
                    }
                    self.prompt_rx = None;
                    self.remote_prompt_rx = None;
                    self.busy = false;
                    self.push_toast("interrupted");
                }
            }
            Action::Submit => match self.mode {
                Mode::Normal => self.submit().await,
                Mode::Sessions => {
                    let session = self.sessions.get(self.selection).cloned();
                    match session {
                        Some(session) => self.switch_session(session),
                        None => self.status = "no sessions".to_owned(),
                    }
                }
                Mode::Models => {
                    let labels = self.model_labels();
                    if let Some(label) = labels.get(self.selection) {
                        let model = catalog::key_from_label(label);
                        self.apply_model(&model).await;
                    }
                    self.mode = Mode::Normal;
                }
                Mode::Permission => {
                    use opencode_core::permission::Reply;
                    let session_id = self.session.info.id.clone();
                    if let Some(id) = self.pending_permission.take() {
                        if let Some(remote) = self.remote.clone() {
                            if let Err(error) = remote.reply_permission(&session_id, &id, "once").await {
                                self.push_toast(format!("permission failed: {error}"));
                            } else {
                                self.output.push(format!("approved {id}"));
                            }
                        } else {
                            self.session.permission.respond_request(&session_id, &id, Reply::Once);
                            self.output.push(format!("approved {id}"));
                        }
                    } else if let Some((permission, pattern)) = self.permissions.pop() {
                        self.output.push(format!("approved {permission}:{pattern}"));
                    }
                    self.mode = Mode::Normal;
                }
                Mode::Search => {
                    self.status = format!("search: {}", self.search_query);
                    self.mode = Mode::Normal;
                }
                Mode::ConfirmDelete => {
                    let id = self.confirm_delete.take().unwrap_or_default();
                    self.mode = Mode::Normal;
                    self.delete_session(&id).await;
                }
                Mode::Mcp => {
                    let name = self.mcp_labels().get(self.selection).cloned().unwrap_or_default();
                    let name = name.split_whitespace().nth(1).unwrap_or("").to_owned();
                    if self.input.is_empty() {
                        self.status = format!("mcp {name}: enter a command to add a server");
                    } else {
                        let command = self.input.clone();
                        let mut servers = self.mcp_map();
                        servers.insert(
                            name.clone(),
                            serde_json::json!({"type": "local", "command": command}),
                        );
                        self.set_mcp_map(servers);
                        self.input.clear();
                        self.cursor = 0;
                        self.status = format!("mcp {name}: added");
                    }
                }
                Mode::Worktree => {
                    if self.input.is_empty() {
                        self.status = "enter a worktree name, then press enter".to_owned();
                    } else {
                        let name = self.input.clone();
                        self.input.clear();
                        self.cursor = 0;
                        self.create_worktree(&name);
                    }
                }
                Mode::Subagents => {
                    let label = self.subagent_labels().get(self.selection).cloned().unwrap_or_default();
                    let agent = label.trim().trim_start_matches('●').trim_start_matches('↳').trim();
                    let agent = agent.split_whitespace().next().unwrap_or("build").to_owned();
                    self.apply_agent(&agent).await;
                    self.mode = Mode::Normal;
                    self.status = format!("agent: {agent}");
                }
                Mode::Agents => {
                    let agent = AGENTS[self.selection.min(AGENTS.len() - 1)];
                    self.apply_agent(agent).await;
                    self.mode = Mode::Normal;
                    self.status = format!("agent: {agent}");
                }
                Mode::Connect => self.begin_login(),
                Mode::Projects => {
                    let directories = self.project_labels();
                    if let Some(directory) = directories.get(self.selection) {
                        let config = Config::load(std::path::Path::new(directory));
                        self.config = config;
                        self.session = Session::create_with(std::path::Path::new(directory), &self.config, self.session.permission.auto);
                        self.resubscribe();
                        self.rebuild_transcript();
                        self.mode = Mode::Normal;
                        self.status = format!("project: {directory}");
                    }
                }
                _ => self.mode = Mode::Normal,
            },
            Action::Up => match self.mode {
                Mode::Normal => {
                    if let Some(previous) = self.history.previous() {
                        self.input = previous;
                        self.cursor = self.input.len();
                    }
                }
                Mode::Mini => {}
                _ => self.selection = self.selection.saturating_sub(1),
            },
            Action::Down => match self.mode {
                Mode::Normal => {
                    if let Some(next) = self.history.next() {
                        self.input = next;
                        self.cursor = self.input.len();
                    }
                }
                _ => self.selection = (self.selection + 1).min(self.selection_max()),
            },
            Action::Left => self.cursor = self.cursor.saturating_sub(1),
            Action::Right => self.cursor = (self.cursor + 1).min(self.input.len()),
            Action::Home => {
                if self.mode == Mode::Models {
                    self.selection = 0;
                } else {
                    self.cursor = 0;
                }
            }
            Action::End => {
                if self.mode == Mode::Models {
                    self.selection = self.selection_max();
                } else {
                    self.cursor = self.input.len();
                }
            }
            Action::Backspace => self.delete_before(),
            Action::Delete => self.delete_after(),
            Action::DeleteToStart => {
                self.input.truncate(0);
                self.cursor = 0;
            }
            Action::DeleteToLineEnd => {
                self.input.truncate(self.cursor);
            }
            Action::DeleteWordBackward => {
                let boundary = self.word_boundary(false);
                self.input.drain(boundary..self.cursor);
                self.cursor = boundary;
            }
            Action::DeleteWordForward => {
                let boundary = self.word_boundary(true);
                self.input.drain(self.cursor..boundary);
            }
            Action::WordForward => self.cursor = self.word_boundary(true),
            Action::WordBackward => self.cursor = self.word_boundary(false),
            Action::Newline => self.insert_char('\n'),
            Action::Sessions => self.open_sessions().await,
            Action::Models => self.open_models(),
            Action::Help => self.mode = Mode::Help,
            Action::Diff => {
                // TS binds ctrl+d to session.delete in the session list and to
                // half-page scrolling in the diff view; keep the native diff
                // binding everywhere else.
                if self.mode == Mode::Sessions {
                    self.begin_delete();
                    return;
                }
                self.diff = opencode_core::vcs::Vcs::default()
                    .diff(std::path::Path::new(&self.session.info.location.directory));
                self.mode = Mode::Diff;
            }
            Action::Search => {
                self.mode = Mode::Search;
                self.input.clear();
                self.cursor = 0;
                self.search_query.clear();
            }
            Action::ScrollUp => self.scroll = self.scroll.saturating_sub(1),
            Action::ScrollDown => self.scroll += 1,
            Action::Stash => {
                self.history.stash_push(&self.input);
                self.input.clear();
                self.cursor = 0;
                self.status = "stashed".to_owned();
            }
            Action::Editor => {
                if let Some(text) = self.edit_external() {
                    self.input = text;
                    self.cursor = self.input.len();
                }
            }
            Action::Theme => self.cycle_theme(),
            Action::Mini => self.mode = Mode::Mini,
            Action::Mcp => {
                self.mode = Mode::Mcp;
                self.selection = 0;
                self.status = "mcp servers".to_owned();
            }
            Action::Worktree => {
                self.refresh_worktrees();
                self.mode = Mode::Worktree;
                self.selection = 0;
                self.status = "worktrees".to_owned();
            }
            Action::Subagents => {
                self.refresh_children();
                self.mode = Mode::Subagents;
                self.selection = 0;
                self.status = "subagents".to_owned();
            }
            Action::AgentsDialog => {
                self.mode = Mode::Agents;
                self.selection = 0;
                self.status = "agents".to_owned();
            }
            Action::Connect => {
                self.mode = Mode::Connect;
                self.selection = 0;
                self.status = "connect: choose a provider".to_owned();
            }
            Action::Projects => {
                self.mode = Mode::Projects;
                self.selection = 0;
                self.status = "projects".to_owned();
            }
            Action::Settings => {
                self.status = format!("keybindings: {} bindings; edit keybinds in opencode.json", self.keymap.bindings.len());
            }
            Action::Status | Action::Usage => {
                self.output.push(format!(
                    "status: {} │ {} │ {} messages │ {}",
                    self.session.info.id,
                    self.active_model(),
                    self.session.messages.len(),
                    if self.busy { "busy" } else { "ready" }
                ));
                self.status = "ready".to_owned();
            }
            Action::SessionNew => {
                self.execute_command(crate::commands::Command::New).await;
            }
            Action::SessionDelete => self.begin_delete(),
            Action::SessionRename => {
                self.mode = Mode::Normal;
                self.input = format!("/rename {}", self.session.info.title);
                self.cursor = self.input.len();
                self.status = "rename: edit and press enter".to_owned();
            }
            Action::SessionExport => {
                self.execute_command(crate::commands::Command::Export).await;
            }
            Action::CloseTab | Action::ReopenTab => {
                if action == Action::ReopenTab {
                    if let Some(id) = self.closed_tabs.pop() {
                        self.restore_tab(&id).await;
                    }
                } else {
                    let id = self.session.info.id.clone();
                    self.tabs.retain(|tab| tab != &id);
                    self.closed_tabs.push(id);
                    self.select_tab(1).await;
                }
            }
            Action::NextTab => self.select_tab(1).await,
            Action::PrevTab => self.select_tab(-1).await,
            Action::CycleRecent => {
                if let Some(model) = self.preference.cycle_recent(&self.active_model(), false) {
                    self.apply_model(&model).await;
                }
            }
            Action::CycleRecentReverse => {
                if let Some(model) = self.preference.cycle_recent(&self.active_model(), true) {
                    self.apply_model(&model).await;
                }
            }
            Action::CycleFavorite => {
                if let Some(model) = self.preference.cycle_favorite(&self.active_model()) {
                    self.apply_model(&model).await;
                }
            }
            Action::ToggleFavorite => {
                if self.mode == Mode::Mcp {
                    let name = self
                        .mcp_labels()
                        .get(self.selection)
                        .and_then(|label| label.split_whitespace().nth(1))
                        .unwrap_or("")
                        .to_owned();
                    if name.is_empty() {
                        self.status = "no MCP server selected".to_owned();
                    } else if !self.mcp_disabled.remove(&name) {
                        self.mcp_disabled.insert(name.clone());
                        self.status = format!("mcp {name}: disabled");
                    } else {
                        self.status = format!("mcp {name}: enabled");
                    }
                } else {
                    let model = catalog::key_from_label(
                        self.model_labels().get(self.selection).map(String::as_str).unwrap_or(""),
                    );
                    self.preference.toggle_favorite(&model);
                    self.push_toast(format!("favorite: {model}"));
                }
            }
            Action::AgentNext | Action::AgentPrev => {
                let current = self.active_agent();
                let index = AGENTS.iter().position(|agent| *agent == current).unwrap_or(0) as isize;
                let delta = if action == Action::AgentNext { 1 } else { -1 };
                let next = (index + delta).rem_euclid(AGENTS.len() as isize) as usize;
                let agent = AGENTS[next];
                self.apply_agent(agent).await;
                self.push_toast(format!("agent: {agent}"));
            }
            Action::Timeline => {
                self.execute_command(crate::commands::Command::Timeline).await;
            }
            Action::Compact => {
                self.execute_command(crate::commands::Command::Compact).await;
            }
            Action::Undo => {
                self.execute_command(crate::commands::Command::Undo).await;
            }
            Action::Redo => {
                self.execute_command(crate::commands::Command::Redo).await;
            }
            Action::Copy => {
                self.execute_command(crate::commands::Command::Copy).await;
            }
            Action::Approve | Action::Reject | Action::Unknown => {}
        }
    }

    fn begin_delete(&mut self) {
        let id = if self.mode == Mode::Sessions {
            self.sessions
                .get(self.selection)
                .map(|session| session.info.id.clone())
                .unwrap_or_else(|| self.session.info.id.clone())
        } else {
            self.session.info.id.clone()
        };
        self.confirm_delete = Some(id);
        self.mode = Mode::ConfirmDelete;
        self.status = "delete session? (y/n)".to_owned();
    }

    async fn apply_agent(&mut self, agent: &str) {
        let id = self.session.info.id.clone();
        if let Some(remote) = self.remote.clone() {
            if let Err(error) = remote.set_agent(&id, agent).await {
                self.push_toast(format!("agent failed: {error}"));
                return;
            }
        }
        self.session_agents.insert(id, agent.to_owned());
    }

    async fn apply_model(&mut self, model: &str) {
        let id = self.session.info.id.clone();
        if let Some(remote) = self.remote.clone() {
            if let Err(error) = remote.set_model(&id, model).await {
                self.push_toast(format!("model failed: {error}"));
                return;
            }
        }
        self.session_models.insert(id, model.to_owned());
        self.preference.select(model);
        self.output.push(format!("model: {model}"));
        self.push_toast(format!("model: {model}"));
    }

    /// Move the active session to one of the listed worktrees (TS
    /// `dialog-workspaces` → session.move).
    fn move_session_to_worktree(&mut self, index: usize) {
        let Some(directory) = self.worktrees.get(index).cloned() else {
            self.status = "no worktree selected".to_owned();
            return;
        };
        self.session.info.location.directory = directory.clone();
        self.persist_session();
        self.status = format!("moved session to {directory}");
    }

    fn create_worktree(&mut self, name: &str) {
        let root = std::path::PathBuf::from(&self.session.info.location.directory);
        let target = root.parent().unwrap_or(&root).join(name);
        let result = std::process::Command::new("git")
            .args(["worktree", "add", "-b", name])
            .arg(&target)
            .current_dir(&root)
            .output();
        match result {
            Ok(output) if output.status.success() => {
                self.refresh_worktrees();
                self.push_toast(format!("worktree: {}", target.display()));
            }
            Ok(output) => self.push_toast(format!(
                "worktree failed: {}",
                String::from_utf8_lossy(&output.stderr).trim()
            )),
            Err(error) => self.push_toast(format!("worktree failed: {error}")),
        }
    }

    fn edit_external(&self) -> Option<String> {
        let editor = std::env::var("EDITOR").unwrap_or_else(|_| "vi".to_owned());
        let path = std::env::temp_dir().join(format!("opencode-editor-{}", opencode_util::uid("t")));
        std::fs::write(&path, &self.input).ok()?;
        let status = std::process::Command::new(editor).arg(&path).status().ok()?;
        if !status.success() {
            return None;
        }
        let text = std::fs::read_to_string(&path).ok()?;
        let _ = std::fs::remove_file(&path);
        Some(text)
    }

    /// Add OSC 8 hyperlinks to any URLs in the rendered output.
    pub fn apply_links(buffer: &mut Buffer) {
        for y in 0..buffer.height {
            let line: String = (0..buffer.width)
                .map(|x| buffer.cells[y * buffer.width + x].ch)
                .collect();
            if let Some(index) = line.find("http://").or_else(|| line.find("https://")) {
                let end = line[index..]
                    .find(char::is_whitespace)
                    .map(|offset| index + offset)
                    .unwrap_or(buffer.width);
                let url: String = line[index..end].chars().collect();
                let leaked: &'static str = Box::leak(url.into_boxed_str());
                for x in index..end.min(buffer.width) {
                    buffer.set_link(x, y, leaked);
                }
            }
        }
    }

    pub fn render(&self, buffer: &mut Buffer) {
        buffer.clear();
        let area = Rect::new(0, 0, self.width, self.height);
        let has_tabs = self.tabs.len() > 1;
        let content_top = if has_tabs { 1 } else { 0 };
        let content_height = area.height.saturating_sub(2 + content_top);

        if self.mode == Mode::Mini {
            Mini::new(self.output.clone()).render(buffer, Rect::new(0, content_top, self.width, content_height), &self.theme);
        } else if self.mode == Mode::Diff {
            DiffView::new(&self.diff).render(buffer, Rect::new(0, content_top, self.width, content_height));
        } else {
            let visible: Vec<&str> = self.output.iter().skip(self.scroll).take(content_height).map(String::as_str).collect();
            Markdown::new(&visible.join("\n")).render(buffer, Rect::new(0, content_top, self.width, content_height));
        }

        if has_tabs {
            let mut line = String::new();
            for (index, id) in self.tabs.iter().enumerate() {
                let marker = if id == &self.session.info.id { "●" } else if self.unread.get(id).copied().unwrap_or(false) { "*" } else { "○" };
                line.push_str(&format!("{marker}{} {}", index + 1, &id[..id.len().min(10)]));
                line.push(' ');
            }
            buffer.write(0, 0, &line, Style::default().fg(self.theme.accent));
        }

        if matches!(self.mode, Mode::Normal | Mode::Search)
            || matches!(self.mode, Mode::Mcp | Mode::Worktree)
        {
            let prompt_line = format!("> {}", self.input);
            buffer.write(0, content_top + content_height, &prompt_line, Style::default().fg(self.theme.accent));
            let cursor_x = self.input[..self.cursor.min(self.input.len())].chars().count() + 2;
            if cursor_x < self.width {
                buffer.put(cursor_x, content_top + content_height, '▏', Style::default().fg(self.theme.primary));
            }
        }

        Self::apply_links(buffer);

        if !self.toasts.is_empty() && self.toast_until.is_some() {
            let toast = self.toasts.last().map(String::as_str).unwrap_or("");
            buffer.fill(
                Rect::new(0, area.height.saturating_sub(2), self.width, 1),
                ' ',
                Style::default().bg(self.theme.background),
            );
            buffer.write(
                1,
                area.height.saturating_sub(2),
                &format!("! {toast}"),
                Style::default().fg(self.theme.accent),
            );
        }

        StatusBar::new(
            &format!(" {} │ {} │ {} ", self.session.info.title, self.active_model(), self.status),
            &format!("ctrl+c quit │ {}", self.theme.name),
        )
        .render(buffer, Rect::new(0, area.height - 1, self.width, 1));

        self.render_dialog(buffer, content_top, content_height, area);
    }

    fn render_dialog(&self, buffer: &mut Buffer, top: usize, height: usize, area: Rect) {
        let rect = Rect::new(4, 3 + top, self.width.saturating_sub(8), height.saturating_sub(4));
        match self.mode {
            Mode::Sessions => {
                let labels = self.session_labels();
                let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                List::new(refs).selected(self.selection).render(buffer, rect);
            }
            Mode::Models => {
                let labels = self.model_labels();
                let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                List::new(refs).selected(self.selection).render(buffer, rect);
            }
            Mode::Help => {
                Dialog::new("help")
                    .body(vec![
                        "enter  submit prompt",
                        "ctrl+p commands    ctrl+b sessions",
                        "ctrl+m models      ctrl+d diff",
                        "ctrl+f search      esc close",
                        "ctrl+x leader      f2 recent model",
                        "/help lists every slash command",
                    ])
                    .footer("esc: close")
                    .render(buffer, rect);
            }
            Mode::Permission => {
                let pending = self
                    .pending_permission
                    .clone()
                    .or_else(|| {
                        self.permissions
                            .last()
                            .map(|(permission, pattern)| format!("{permission}:{pattern}"))
                    })
                    .unwrap_or_default();
                let mut body = vec![pending.as_str()];
                for detail in &self.permission_details {
                    body.push(detail.as_str());
                }
                body.push("1 once  2 always  3 reject");
                if !self.permission_feedback.is_empty() {
                    body.push(self.permission_feedback.as_str());
                }
                Dialog::new("permission").body(body).footer("1/2/3: decide").render(buffer, rect);
            }
            Mode::Diff => {
                buffer.write(0, top + height, "diff review │ esc: close", Style::default().fg(self.theme.accent));
            }
            Mode::Search => {
                buffer.write(0, top + height, &format!("> {}", self.input), Style::default().fg(self.theme.accent));
            }
            Mode::Mcp => {
                let labels = self.mcp_labels();
                let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                List::new(refs).selected(self.selection).render(buffer, rect);
                Dialog::new("mcp servers")
                    .body(vec![
                        "space  enable/disable",
                        "enter  add server (type command)",
                    ])
                    .footer("esc: close")
                    .render(buffer, Rect::new(4, area.height.saturating_sub(7), self.width.saturating_sub(8), 6));
            }
            Mode::Worktree => {
                let refs: Vec<&str> = self.worktrees.iter().map(String::as_str).collect();
                List::new(refs).selected(self.selection).render(buffer, rect);
                Dialog::new("worktrees")
                    .body(vec!["type a name + enter to create", "ctrl+x t opens this dialog"])
                    .footer("esc: close")
                    .render(buffer, Rect::new(4, area.height.saturating_sub(7), self.width.saturating_sub(8), 6));
            }
            Mode::Subagents => {
                let labels = self.subagent_labels();
                let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                List::new(refs).selected(self.selection).render(buffer, rect);
            }
            Mode::Agents => {
                let refs: Vec<&str> = AGENTS.to_vec();
                List::new(refs).selected(self.selection).render(buffer, rect);
            }
            Mode::Connect => {
                let refs: Vec<&str> = PROVIDERS.to_vec();
                List::new(refs).selected(self.selection).render(buffer, rect);
                Dialog::new("connect")
                    .body(vec!["enter  start device login", "esc close"])
                    .footer("enter: connect")
                    .render(buffer, Rect::new(4, area.height.saturating_sub(7), self.width.saturating_sub(8), 6));
            }
            Mode::Projects => {
                let labels = self.project_labels();
                let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                List::new(refs).selected(self.selection).render(buffer, rect);
            }
            Mode::ConfirmDelete => {
                let id = self.confirm_delete.clone().unwrap_or_default();
                Dialog::new("delete session")
                    .body(vec![&format!("delete {id}?"), "y: delete  n: cancel"])
                    .footer("y: confirm")
                    .render(buffer, Rect::new(4, 6 + top, self.width.saturating_sub(8), 7));
            }
            Mode::Normal | Mode::Mini => {}
        }
    }

    pub fn snapshot(&self, width: usize, height: usize) -> String {
        let mut buffer = Buffer::new(width, height);
        self.render(&mut buffer);
        buffer.to_plain()
    }

    /// Run the interactive app on a real terminal.
    pub async fn run<S: EventSource>(&mut self, mut source: S) -> std::io::Result<()> {
        use crossterm::execute;
        use crossterm::terminal::{self, EnterAlternateScreen, LeaveAlternateScreen};

        terminal::enable_raw_mode()?;
        let mut stdout = std::io::stdout();
        execute!(stdout, EnterAlternateScreen, crossterm::event::EnableMouseCapture)?;
        let result = self.event_loop(&mut source, &mut stdout).await;
        execute!(stdout, crossterm::event::DisableMouseCapture, LeaveAlternateScreen)?;
        terminal::disable_raw_mode()?;
        result
    }

    async fn event_loop<S: EventSource, W: Write>(
        &mut self,
        source: &mut S,
        stdout: &mut W,
    ) -> std::io::Result<()> {
        loop {
            let mut buffer = Buffer::new(self.width, self.height);
            self.render(&mut buffer);
            write!(stdout, "\x1b[H{}", buffer.to_ansi())?;
            stdout.flush()?;
            if self.quit {
                return Ok(());
            }
            match source.next_event() {
                Some(event) => self.handle_event(event).await,
                None => tokio::time::sleep(std::time::Duration::from_millis(33)).await,
            }
        }
    }
}

/// Read the user's JSON config file as a generic value, tolerating comments.
fn config_json() -> serde_json::Value {
    let path = opencode_util::paths::config_file();
    std::fs::read_to_string(path)
        .ok()
        .map(|text| opencode_util::jsonc::strip_comments(&text))
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or(serde_json::Value::Null)
}

/// Persist the MCP server map back to the user config file.
fn save_mcp(mcp: &BTreeMap<String, serde_json::Value>) {
    let path = opencode_util::paths::config_file();
    let mut value = config_json();
    if !value.is_object() {
        value = serde_json::json!({});
    }
    value["mcp"] = serde_json::to_value(mcp).unwrap_or(serde_json::Value::Null);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, serde_json::to_string_pretty(&value).unwrap_or_default());
}

/// Map a crossterm event into the TUI event type.
pub fn from_crossterm(event: crossterm::event::Event) -> Event {
    use crossterm::event::{Event as CEvent, MouseEventKind};
    match event {
        CEvent::Key(key) => {
            let name = key_name(&key);
            if let Some(ch) = name.strip_prefix("char:") {
                Event::Char(ch.chars().next().unwrap_or('\0'))
            } else {
                Event::Key(name)
            }
        }
        CEvent::Resize(width, height) => Event::Resize(width as usize, height as usize),
        CEvent::Mouse(mouse) => {
            let action = match mouse.kind {
                MouseEventKind::ScrollUp => "wheelup",
                MouseEventKind::ScrollDown => "wheeldown",
                MouseEventKind::Down(_) => "down",
                MouseEventKind::Up(_) => "up",
                MouseEventKind::Moved => "move",
                MouseEventKind::Drag(_) => "drag",
                MouseEventKind::ScrollLeft | MouseEventKind::ScrollRight => "move",
            };
            Event::Mouse {
                x: mouse.column as usize,
                y: mouse.row as usize,
                action: action.to_owned(),
            }
        }
        _ => Event::Tick,
    }
}
