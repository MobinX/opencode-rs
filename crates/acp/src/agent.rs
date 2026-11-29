//! ACP agent backed by the Rust session engine.
//!
//! Port of `packages/cli/src/acp/{service,agent,sessions,turn}.ts`. Sessions
//! are persisted through the core `Database`, prompts stream updates as they
//! are produced, and core permission asks are bridged to
//! `session/request_permission` client requests.

use crate::channel::Channel;
use crate::content;
use crate::error::RequestError;
use crate::protocol::{Notification, OutboundMessage, Request, Response, AUTH_REQUIRED};
use crate::tool;
use crate::translate::{self, TurnState};
use opencode_config::Config;
use opencode_core::database::Database;
use opencode_core::event::Event;
use opencode_core::permission::{Reply, Service as PermissionService};
use opencode_core::session::Session;
use opencode_plugin_abi::Registry;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::{Arc, Mutex};
use tokio::sync::{mpsc, oneshot};

pub const AUTH_METHOD_ID: &str = "opencode-login";
pub const DEFAULT_CONTEXT_SIZE: u64 = 200_000;

#[derive(Clone, Debug, Default)]
pub struct ClientCapabilities {
    pub child_session_updates: bool,
    pub form_elicitation: bool,
    pub compaction: bool,
    pub terminal_auth: bool,
    pub terminal_auth_meta: bool,
}

#[derive(Clone)]
pub struct SessionEntry {
    pub session: Session,
    pub cwd: String,
    pub model: Option<String>,
    pub mode: Option<String>,
    pub additional_directories: Vec<String>,
    pub mcp_servers: Vec<Value>,
    pub prompted: bool,
}

pub type Sessions = Arc<Mutex<BTreeMap<String, SessionEntry>>>;

pub type OutboundReceiver = mpsc::UnboundedReceiver<OutboundMessage>;

pub struct Agent {
    pub config: Config,
    pub registry: Registry,
    pub sessions: Sessions,
    /// Kept for callers that drive the agent without the stdio loop.
    pub notifications: Vec<Notification>,
    /// Session ids for which the client sent an id-less `session/cancel`.
    pub cancelled: BTreeSet<String>,
    pub channel: Channel,
    pub database: Option<Arc<Database>>,
    pub capabilities: ClientCapabilities,
    pub authenticated: bool,
    pub spawn_prompts: bool,
    pub auto: bool,
    cancel_signals: Arc<Mutex<BTreeMap<String, oneshot::Sender<()>>>>,
    receiver: Option<OutboundReceiver>,
}

impl Agent {
    pub fn new(config: Config, registry: Registry) -> Self {
        let (channel, receiver) = Channel::new();
        Self {
            config,
            registry,
            sessions: Arc::new(Mutex::new(BTreeMap::new())),
            notifications: Vec::new(),
            cancelled: BTreeSet::new(),
            channel,
            database: None,
            capabilities: ClientCapabilities::default(),
            authenticated: false,
            spawn_prompts: false,
            auto: false,
            cancel_signals: Arc::new(Mutex::new(BTreeMap::new())),
            receiver: Some(receiver),
        }
    }

    /// Thread the CLI auto-approve flag into every session's permission
    /// engine (TS passes config and auto through the server to the core).
    pub fn with_auto(mut self, auto: bool) -> Self {
        self.auto = auto;
        self
    }

    /// Persist sessions to a caller-chosen database.
    pub fn with_database_at(mut self, path: &Path) -> Self {
        self.database = Database::open(path).ok().map(Arc::new);
        self
    }

    /// Configure the stdio driver: persist sessions and let prompts run in
    /// their own tasks so permission replies and cancellation stay responsive.
    pub fn with_stdio(mut self) -> Self {
        self.database = Database::open(&Database::default_path()).ok().map(Arc::new);
        self.spawn_prompts = true;
        self
    }

    pub fn take_receiver(&mut self) -> Option<OutboundReceiver> {
        self.receiver.take()
    }

    /// Client→agent notifications have no id and get no response. TS uses
    /// `session/cancel` to interrupt the in-flight turn.
    pub async fn notify(&mut self, notification: &Notification) {
        let session_id = notification
            .params
            .as_ref()
            .and_then(|params| params.get("sessionId"))
            .and_then(Value::as_str)
            .map(str::to_owned);
        if notification.method == "session/cancel" || notification.method == "$/cancel_request" {
            if let Some(id) = session_id {
                self.cancelled.insert(id.clone());
                cancel_session_forms(&id);
                if let Some(sender) = self.cancel_signals.lock().expect("acp cancel lock").remove(&id) {
                    let _ = sender.send(());
                }
            }
        }
    }

    /// Emit a notification both to the stdio writer and to the legacy buffer
    /// inspected by direct API callers.
    fn emit_notification(&mut self, method: &str, params: Value) {
        let notification = Notification {
            jsonrpc: "2.0".to_owned(),
            method: method.to_owned(),
            params: Some(params),
        };
        self.notifications.push(notification.clone());
        self.channel.send(OutboundMessage::Notification(notification));
    }

    pub async fn handle(&mut self, request: &Request) -> Response {
        let params = request.params.clone().unwrap_or(Value::Null);
        let result = self.dispatch(&request.method, &params, &request.id).await;
        // A spawned prompt writes its own response when the turn settles.
        let deferred = self.spawn_prompts
            && request.method == "session/prompt"
            && result.as_ref().is_ok_and(Value::is_null);
        match result {
            Ok(result) => Response {
                jsonrpc: "2.0".to_owned(),
                id: request.id.clone(),
                result: Some(result),
                error: None,
                deferred,
            },
            Err(error) => {
                let mut response = error.into_response(request.id.clone());
                response.deferred = deferred;
                response
            }
        }
    }

    async fn dispatch(&mut self, method: &str, params: &Value, request_id: &Value) -> Result<Value, RequestError> {
        match method {
            "initialize" => self.initialize(params),
            "authenticate" => self.authenticate(params),
            "session/new" => self.new_session(params),
            "session/load" => self.load_session(params),
            "session/list" => self.list_sessions(params),
            "session/delete" => self.delete_session(params),
            "session/resume" => self.resume_session(params),
            "session/close" => self.close_session(params),
            "session/fork" => self.fork_session(params),
            "session/set_config_option" => self.set_config_option(params),
            "session/set_mode" => self.set_mode(params),
            "_session/steering" => self.steer(params),
            "session/cancel" => {
                if let Ok(session_id) = Self::session_id(params) {
                    self.cancel(&session_id);
                }
                Ok(json!({ "cancelled": true }))
            }
            "session/prompt" => self.prompt(params, request_id).await,
            _ => Err(RequestError::method_not_found(method)),
        }
    }

    fn session_id(params: &Value) -> Result<String, RequestError> {
        params
            .get("sessionId")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| RequestError::invalid_request("sessionId is required", Some("sessionId")))
    }

    fn initialize(&mut self, params: &Value) -> Result<Value, RequestError> {
        let client = params.get("clientCapabilities");
        let terminal_auth = client
            .and_then(|caps| caps.get("auth"))
            .and_then(|auth| auth.get("terminal"))
            .is_some_and(|value| !value.is_null());
        let terminal_auth_meta = client
            .and_then(|caps| caps.get("_meta"))
            .and_then(|meta| meta.get("terminal-auth"))
            == Some(&json!(true));
        self.capabilities = ClientCapabilities {
            child_session_updates: client
                .and_then(|caps| caps.get("_meta"))
                .and_then(|meta| meta.get("opencode/child-session-updates"))
                == Some(&json!(true)),
            form_elicitation: client
                .and_then(|caps| caps.get("elicitation"))
                .and_then(|e| e.get("form"))
                .is_some_and(|value| !value.is_null()),
            compaction: client
                .and_then(|caps| caps.get("session"))
                .and_then(|session| session.get("compaction"))
                .is_some_and(|value| !value.is_null()),
            terminal_auth,
            terminal_auth_meta,
        };
        let mut auth_method = json!({
            "description": "Run `opencode auth login` in the terminal",
            "name": "Login with opencode",
            "id": AUTH_METHOD_ID,
        });
        if terminal_auth {
            auth_method["type"] = json!("terminal");
            auth_method["args"] = json!(["--login"]);
        }
        if terminal_auth_meta {
            auth_method["_meta"] = json!({
                "terminal-auth": { "command": "opencode", "args": ["auth", "login"], "label": "OpenCode Login" },
            });
        }
        Ok(json!({
            "protocolVersion": 1,
            "agentCapabilities": {
                "loadSession": true,
                "mcpCapabilities": { "http": true, "sse": false },
                "promptCapabilities": { "embeddedContext": true, "image": true },
                "sessionCapabilities": {
                    "additionalDirectories": {},
                    "close": {},
                    "delete": {},
                    "fork": {},
                    "list": {},
                    "resume": {},
                },
                "_meta": { "opencode/child-session-updates": true },
            },
            "authMethods": [auth_method],
            "_meta": { "steering": { "supported": true } },
            "agentInfo": { "name": "OpenCode", "version": "2.4.1" },
        }))
    }

    fn authenticate(&mut self, params: &Value) -> Result<Value, RequestError> {
        let method_id = params.get("methodId").and_then(Value::as_str).unwrap_or_default();
        if method_id != AUTH_METHOD_ID {
            return Err(RequestError::unknown_auth_method(method_id));
        }
        self.authenticated = true;
        Ok(json!({}))
    }

    fn validate_cwd(cwd: &str) -> Result<(), RequestError> {
        if !Path::new(cwd).is_absolute() {
            return Err(RequestError::invalid_request(
                format!("cwd must be an absolute path: {cwd}"),
                Some("cwd"),
            ));
        }
        Ok(())
    }

    fn directories(&self, cwd: &str, params: &Value) -> Result<Vec<String>, RequestError> {
        Self::validate_cwd(cwd)?;
        let mut result = Vec::new();
        if let Some(directories) = params.get("additionalDirectories").and_then(Value::as_array) {
            for directory in directories.iter().filter_map(Value::as_str) {
                if !Path::new(directory).is_absolute() || directory.contains('*') || directory.contains('?') {
                    return Err(RequestError::invalid_additional_directory(directory));
                }
                if !result.contains(&directory.to_owned()) && directory != cwd {
                    result.push(directory.to_owned());
                }
            }
        }
        Ok(result)
    }

    fn mcp_servers(params: &Value) -> Result<Vec<Value>, RequestError> {
        let servers: Vec<Value> = params
            .get("mcpServers")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if servers.iter().any(|server| {
            server
                .get("type")
                .and_then(Value::as_str)
                .is_some_and(|kind| kind != "http" && kind != "stdio")
        }) {
            return Err(RequestError::invalid_request(
                "Only stdio and HTTP MCP servers are supported",
                Some("mcpServers"),
            ));
        }
        Ok(servers)
    }

    fn activate_directories(entry: &mut SessionEntry, directories: &[String]) {
        if directories.is_empty() {
            return;
        }
        let mut rules = BTreeMap::new();
        for directory in directories {
            let resource = format!("{directory}/*");
            rules.insert(format!("external_directory:{resource}"), "allow".to_owned());
        }
        entry.session.permission.set(rules);
        entry.additional_directories = directories.to_vec();
    }

    fn config_options(&self, entry: &SessionEntry) -> Vec<Value> {
        let model = entry
            .model
            .clone()
            .unwrap_or_else(|| self.config.model.clone());
        let mode = entry.mode.clone().unwrap_or_else(|| "build".to_owned());
        vec![
            json!({
                "id": "model",
                "name": "Model",
                "category": "model",
                "type": "select",
                "currentValue": model,
                "options": [{ "value": model, "name": model }],
            }),
            json!({
                "id": "mode",
                "name": "Session Mode",
                "category": "mode",
                "type": "select",
                "currentValue": mode,
                "options": [
                    { "value": "build", "name": "Build", "description": "Default agent with all tools" },
                    { "value": "plan", "name": "Plan", "description": "Read-only planning agent" },
                    { "value": "general", "name": "General", "description": "General subagent" },
                ],
            }),
        ]
    }

    fn available_commands(&mut self, session_id: &str) {
        let mut commands = vec![json!({
            "name": "compact",
            "description": "Compact the session",
        })];
        for name in self.registry.names() {
            commands.push(json!({ "name": name, "description": name }));
        }
        self.emit_notification(
            "session/update",
            json!({
                "sessionId": session_id,
                "update": { "sessionUpdate": "available_commands_update", "availableCommands": commands },
            }),
        );
    }

    fn persist(&self, entry: &SessionEntry) {
        if let Some(database) = &self.database {
            let _ = entry.session.persist(database);
        }
    }

    fn new_session(&mut self, params: &Value) -> Result<Value, RequestError> {
        let cwd = params.get("cwd").and_then(Value::as_str).unwrap_or(".");
        let directories = self.directories(cwd, params)?;
        let mcp_servers = Self::mcp_servers(params)?;
        let session = Session::create_with(Path::new(cwd), &self.config, self.auto);
        let id = session.info.id.clone();
        let mut entry = SessionEntry {
            session,
            cwd: cwd.to_owned(),
            model: None,
            mode: None,
            additional_directories: Vec::new(),
            mcp_servers,
            prompted: false,
        };
        Self::activate_directories(&mut entry, &directories);
        self.persist(&entry);
        let config_options = self.config_options(&entry);
        self.sessions.lock().expect("acp sessions lock").insert(id.clone(), entry);
        self.available_commands(&id);
        Ok(json!({ "sessionId": id, "configOptions": config_options }))
    }

    fn load_session(&mut self, params: &Value) -> Result<Value, RequestError> {
        let session_id = Self::session_id(params)?;
        let cwd = params.get("cwd").and_then(Value::as_str).unwrap_or(".");
        let directories = self.directories(cwd, params)?;
        let mcp_servers = Self::mcp_servers(params)?;
        if !self.sessions.lock().expect("acp sessions lock").contains_key(&session_id) {
            let session = self
                .database
                .as_ref()
                .and_then(|database| Session::restore_with(database, &session_id, &self.config, self.auto).ok())
                .ok_or_else(|| RequestError::session_not_found(&session_id))?;
            if !session.info.directory().is_empty() && session.info.directory() != cwd {
                return Err(RequestError::session_directory_mismatch(
                    &session_id,
                    cwd,
                    session.info.directory(),
                ));
            }
            self.sessions.lock().expect("acp sessions lock").insert(
                session_id.clone(),
                SessionEntry {
                    session,
                    cwd: cwd.to_owned(),
                    model: None,
                    mode: None,
                    additional_directories: Vec::new(),
                    mcp_servers: mcp_servers.clone(),
                    prompted: true,
                },
            );
        }
        let mut sessions = self.sessions.lock().expect("acp sessions lock");
        let entry = sessions.get_mut(&session_id).ok_or_else(|| RequestError::session_not_found(&session_id))?;
        Self::activate_directories(entry, &directories);
        entry.mcp_servers = mcp_servers;
        let replay = {
            let current_cwd = entry.cwd.clone();
            translate::replay_updates(&session_id, entry.session.messages(), &current_cwd)
        };
        let config_options = self.config_options(entry);
        drop(sessions);
        for update in replay {
            if let Ok(notification) = serde_json::from_value::<Notification>(update) {
                self.notifications.push(notification.clone());
                self.channel.send(OutboundMessage::Notification(notification));
            }
        }
        self.available_commands(&session_id);
        Ok(json!({ "configOptions": config_options }))
    }

    fn list_sessions(&self, params: &Value) -> Result<Value, RequestError> {
        let cwd_filter = params
            .get("cwd")
            .and_then(Value::as_str)
            .filter(|cwd| !cwd.is_empty());
        if let Some(cwd) = cwd_filter {
            Self::validate_cwd(cwd)?;
        }
        let cursor = params.get("cursor").and_then(Value::as_str).unwrap_or_default();
        let mut infos: Vec<opencode_core::session::Info> = self
            .database
            .as_ref()
            .and_then(|database| database.list_sessions().ok())
            .unwrap_or_default();
        for entry in self.sessions.lock().expect("acp sessions lock").values() {
            if !infos.iter().any(|info| info.id == entry.session.info.id) {
                infos.push(entry.session.info.clone());
            }
        }
        infos.sort_by(|a, b| b.time.updated.cmp(&a.time.updated));
        let start = if cursor.is_empty() {
            0
        } else {
            infos
                .iter()
                .position(|info| info.id == cursor)
                .map(|index| index + 1)
                .unwrap_or(0)
        };
        let page: Vec<&opencode_core::session::Info> = infos.iter().skip(start).take(100).collect();
        let sessions: Vec<Value> = page
            .into_iter()
            .filter(|info| cwd_filter.is_none_or(|cwd| info.directory() == cwd))
            .map(|info| {
                let mut session = json!({
                    "sessionId": info.id,
                    "cwd": info.directory(),
                    "title": if info.title.is_empty() { "New session" } else { &info.title },
                    "updatedAt": iso8601(info.time.updated),
                });
                if let Some(parent) = &info.parent_id {
                    session["_meta"] = json!({
                        "opencode/child-session": { "id": info.id, "parentID": parent, "title": info.title },
                    });
                }
                session
            })
            .collect();
        let mut result = json!({ "sessions": sessions });
        if let Some(last) = infos.iter().skip(start).take(100).last() {
            if infos.iter().skip(start).count() > 100 {
                result["nextCursor"] = json!(last.id);
            }
        }
        Ok(result)
    }

    fn delete_session(&mut self, params: &Value) -> Result<Value, RequestError> {
        let session_id = Self::session_id(params)?;
        self.cancel(&session_id);
        self.sessions.lock().expect("acp sessions lock").remove(&session_id);
        if let Some(database) = &self.database {
            let _ = database.delete_session(&session_id);
        }
        Ok(json!({}))
    }

    fn resume_session(&mut self, params: &Value) -> Result<Value, RequestError> {
        let session_id = Self::session_id(params)?;
        let cwd = params.get("cwd").and_then(Value::as_str).unwrap_or(".");
        let directories = self.directories(cwd, params)?;
        let mcp_servers = Self::mcp_servers(params)?;
        if !self.sessions.lock().expect("acp sessions lock").contains_key(&session_id) {
            self.load_session(&json!({
                "sessionId": session_id,
                "cwd": cwd,
                "mcpServers": mcp_servers,
            }))?;
        }
        let mut sessions = self.sessions.lock().expect("acp sessions lock");
        let entry = sessions.get_mut(&session_id).ok_or_else(|| RequestError::session_not_found(&session_id))?;
        Self::activate_directories(entry, &directories);
        Ok(json!({ "configOptions": self.config_options(entry) }))
    }

    fn close_session(&mut self, params: &Value) -> Result<Value, RequestError> {
        let session_id = Self::session_id(params)?;
        self.cancel(&session_id);
        self.sessions.lock().expect("acp sessions lock").remove(&session_id);
        Ok(json!({}))
    }

    fn fork_session(&mut self, params: &Value) -> Result<Value, RequestError> {
        let session_id = Self::session_id(params)?;
        let cwd = params.get("cwd").and_then(Value::as_str).unwrap_or(".");
        let directories = self.directories(cwd, params)?;
        let mcp_servers = Self::mcp_servers(params)?;
        let mut sessions = self.sessions.lock().expect("acp sessions lock");
        let source = sessions.get(&session_id).ok_or_else(|| RequestError::session_not_found(&session_id))?;
        let mut session = source.session.clone();
        session.info.id = opencode_util::uid("ses");
        session.info.parent_id = Some(session_id.clone());
        session.info.title = source.session.info.title.clone();
        session.info.touch(opencode_util::now_ms() as i64);
        let mut entry = SessionEntry {
            session,
            cwd: source.cwd.clone(),
            model: source.model.clone(),
            mode: source.mode.clone(),
            additional_directories: Vec::new(),
            mcp_servers,
            prompted: false,
        };
        Self::activate_directories(&mut entry, &directories);
        let id = entry.session.info.id.clone();
        self.persist(&entry);
        let config_options = self.config_options(&entry);
        sessions.insert(id.clone(), entry);
        drop(sessions);
        self.available_commands(&id);
        Ok(json!({ "sessionId": id, "configOptions": config_options }))
    }

    fn set_config_option(&mut self, params: &Value) -> Result<Value, RequestError> {
        let session_id = Self::session_id(params)?;
        let config_id = params.get("configId").and_then(Value::as_str).unwrap_or_default();
        let value = params
            .get("value")
            .and_then(Value::as_str)
            .ok_or_else(|| RequestError::invalid_config_option(config_id))?;
        self.select(&session_id, config_id, value)?;
        let options = {
            let sessions = self.sessions.lock().expect("acp sessions lock");
            let entry = sessions.get(&session_id).ok_or_else(|| RequestError::session_not_found(&session_id))?;
            self.config_options(entry)
        };
        self.emit_notification(
            "session/update",
            json!({
                "sessionId": session_id,
                "update": { "sessionUpdate": "config_option_update", "configOptions": options },
            }),
        );
        Ok(json!({ "configOptions": options }))
    }

    fn set_mode(&mut self, params: &Value) -> Result<Value, RequestError> {
        let session_id = Self::session_id(params)?;
        let mode = params.get("modeId").and_then(Value::as_str).unwrap_or_default();
        self.select(&session_id, "mode", mode)?;
        Ok(json!({}))
    }

    fn select(&self, session_id: &str, config_id: &str, value: &str) -> Result<(), RequestError> {
        let mut sessions = self.sessions.lock().expect("acp sessions lock");
        let entry = sessions
            .get_mut(session_id)
            .ok_or_else(|| RequestError::session_not_found(session_id))?;
        match config_id {
            "mode" => {
                if !["build", "plan", "general"].contains(&value) {
                    return Err(RequestError::invalid_mode(value));
                }
                entry.mode = Some(value.to_owned());
            }
            "model" => {
                if value.is_empty() || (!value.contains('/') && value != self.config.model) {
                    return Err(RequestError::invalid_model(value, None));
                }
                entry.model = Some(value.to_owned());
            }
            "effort" => {
                if value.is_empty() {
                    return Err(RequestError::invalid_effort(value));
                }
            }
            _ => return Err(RequestError::invalid_config_option(config_id)),
        }
        Ok(())
    }

    fn steer(&mut self, params: &Value) -> Result<Value, RequestError> {
        let session_id = Self::session_id(params)?;
        let prompt = content::prepare(
            params
                .get("prompt")
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or(&[]),
        );
        let active = {
            let signals = self.cancel_signals.lock().expect("acp cancel lock");
            signals.contains_key(&session_id)
        };
        if !active {
            return Ok(json!({ "outcome": "promptRequired", "reason": "noRunningTurn" }));
        }
        let mut sessions = self.sessions.lock().expect("acp sessions lock");
        let entry = sessions
            .get_mut(&session_id)
            .ok_or_else(|| RequestError::session_not_found(&session_id))?;
        entry.session.messages.push(opencode_core::session::message::user_with_files(
            &session_id,
            &prompt.text,
            Some(prompt.files),
        ));
        Ok(json!({ "outcome": "injected" }))
    }

    fn cancel(&mut self, session_id: &str) {
        self.cancelled.insert(session_id.to_owned());
        cancel_session_forms(session_id);
        if let Some(sender) = self.cancel_signals.lock().expect("acp cancel lock").remove(session_id) {
            let _ = sender.send(());
        }
    }

    async fn prompt(&mut self, params: &Value, request_id: &Value) -> Result<Value, RequestError> {
        let session_id = Self::session_id(params)?;
        let prepared = content::prepare(
            params
                .get("prompt")
                .and_then(Value::as_array)
                .map(Vec::as_slice)
                .unwrap_or(&[]),
        );
        if prepared.invalid_image {
            return Err(RequestError::invalid_request(
                "image content has no data or uri",
                Some("prompt"),
            ));
        }
        let (cancel_tx, cancel_rx) = oneshot::channel();
        {
            let mut signals = self.cancel_signals.lock().expect("acp cancel lock");
            if signals.contains_key(&session_id) {
                return Err(RequestError::service_failure(
                    format!("Session already has an active ACP prompt: {session_id}"),
                    Some("session"),
                ));
            }
            signals.insert(session_id.clone(), cancel_tx);
        }
        let entry = match self.sessions.lock().expect("acp sessions lock").remove(&session_id) {
            Some(entry) => entry,
            None => {
                self.cancel_signals.lock().expect("acp cancel lock").remove(&session_id);
                return Err(RequestError::session_not_found(&session_id));
            }
        };
        let config = self.config.clone();
        let form_capability = self.capabilities.form_elicitation;
        let registry = self.registry.clone();
        let database = self.database.clone();
        let channel = self.channel.clone();
        let sessions = self.sessions.clone();
        let cancel_signals = self.cancel_signals.clone();
        let id = session_id.clone();
        let request_id = request_id.clone();
        if !self.spawn_prompts {
            // Legacy callers already have earlier notifications in `self.notifications`;
            // drop their channel copies so the prompt drain is not duplicated.
            if let Some(receiver) = self.receiver.as_mut() {
                while receiver.try_recv().is_ok() {}
            }
        }
        let task = async move {
            let result = run_prompt(
                RunPrompt {
                    entry,
                    prepared,
                    config,
                    registry,
                    database,
                    channel: channel.clone(),
                    sessions,
                    cancel_signals,
                    session_id: id,
                    form_capability,
                    cancel_rx,
                },
            )
            .await;
            let response = match result {
                Ok(value) => Response {
                    jsonrpc: "2.0".to_owned(),
                    id: request_id,
                    result: Some(value),
                    error: None,
                    deferred: false,
                },
                Err(error) => error.into_response(request_id),
            };
            channel.respond(response);
        };
        if self.spawn_prompts {
            tokio::spawn(task);
            Ok(Value::Null)
        } else {
            let _ = tokio::spawn(task).await;
            // The spawned task wrote the response into the channel; return the
            // result that belongs to this request so direct callers see it.
            let mut response = None;
            while let Ok(message) = self.receiver.as_mut().map_or(Err(()), |rx| rx.try_recv().map_err(|_| ())) {
                match message {
                    OutboundMessage::Response(candidate) => response = Some(candidate),
                    OutboundMessage::Notification(notification) => self.notifications.push(notification),
                    _ => {}
                }
            }
            let Some(response) = response else {
                return Err(RequestError::service_failure("prompt failed", None));
            };
            match (response.result, response.error) {
                (Some(result), _) => Ok(result),
                (_, Some(error)) => Err(RequestError::new(
                    error.get("code").and_then(Value::as_i64).unwrap_or(-32603),
                    error.get("message").and_then(Value::as_str).unwrap_or("prompt failed"),
                    error.get("data").cloned(),
                )),
                _ => Err(RequestError::service_failure("prompt failed", None)),
            }
        }
    }
}

struct RunPrompt {
    entry: SessionEntry,
    prepared: content::Prepared,
    config: Config,
    registry: Registry,
    database: Option<Arc<Database>>,
    channel: Channel,
    sessions: Sessions,
    cancel_signals: Arc<Mutex<BTreeMap<String, oneshot::Sender<()>>>>,
    session_id: String,
    form_capability: bool,
    cancel_rx: oneshot::Receiver<()>,
}

/// Interrupt every pending form owned by a session so the tool asker unblocks.
fn cancel_session_forms(session_id: &str) {
    let service = opencode_core::form::global();
    for form in service.list(Some(session_id)) {
        if let Some(id) = form.get("id").and_then(Value::as_str) {
            let _ = service.cancel(id, None);
        }
    }
}

async fn run_prompt(input: RunPrompt) -> Result<Value, RequestError> {
    let RunPrompt {
        mut entry,
        prepared,
        config,
        registry,
        database,
        channel,
        sessions,
        cancel_signals,
        session_id,
        form_capability,
        mut cancel_rx,
    } = input;
    let cwd = entry.cwd.clone();
    let initial_title = entry.session.info.title.clone();
    let text = prepared.text.clone();

    // TS treats `/compact` as a builtin command that emits compaction
    // updates. The native core exposes the same compaction primitive; run it
    // here so clients watching `compaction_update` see the lifecycle.
    if text.trim_start().starts_with("/compact") {
        return compact_prompt(
            entry,
            &channel,
            &sessions,
            &cancel_signals,
            &database,
            &session_id,
            &cwd,
        );
    }

    // Subscribe before the prompt so no tool or permission event is missed.
    // Text deltas come from the bus too, carrying core's real message id.
    let mut events = entry.session.bus.subscribe();
    let permission = entry.session.permission.clone();
    let (stop_tx, mut stop_rx) = oneshot::channel();
    let state = Arc::new(Mutex::new(TurnState::default()));
    let pump_state = state.clone();
    let pump_channel = channel.clone();
    let pump_session = session_id.clone();
    let pump_cwd = cwd.clone();
    let pump = tokio::spawn(async move {
        loop {
            tokio::select! {
                biased;
                event = events.recv() => {
                    match event {
                        Ok(event) => {
                            if event.r#type == Event::SessionPermissions {
                                if let Some(id) = event.data.get("id").and_then(Value::as_str) {
                                    let request_id = id.to_owned();
                                    let permission = permission.clone();
                                    let channel = pump_channel.clone();
                                    let session_id = pump_session.clone();
                                    let cwd = pump_cwd.clone();
                                    let data = event.data.clone();
                                    tokio::spawn(async move {
                                        bridge_permission(&channel, &permission, &session_id, &cwd, &request_id, &data).await;
                                    });
                                }
                                continue;
                            }
                            if event.r#type == Event::FormCreated {
                                if let Some(form) = event.data.get("form").cloned() {
                                    let channel = pump_channel.clone();
                                    let service = opencode_core::form::global().clone();
                                    let session = pump_session.clone();
                                    tokio::spawn(async move {
                                        crate::elicitation::bridge_form(
                                            &service,
                                            &channel,
                                            &session,
                                            form_capability,
                                            &form,
                                        )
                                        .await;
                                    });
                                }
                                continue;
                            }
                            let updates = translate::event_updates(&event, &pump_cwd, &pump_session, &mut pump_state.lock().expect("acp turn lock"));
                            for update in updates {
                                if let Ok(notification) = serde_json::from_value::<Notification>(update) {
                                    pump_channel.send(OutboundMessage::Notification(notification));
                                }
                            }
                        }
                        Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
                    }
                }
                _ = &mut stop_rx => break,
            }
        }
    });

    let files = if prepared.files.is_empty() {
        None
    } else {
        Some(prepared.files.clone())
    };
    let mode = entry
        .mode
        .clone()
        .unwrap_or_else(|| "build".to_owned());
    let prompt = entry
        .session
        .prompt_with_agent(&mode, &text, files, &config, &registry, None);
    let mut cancelled = false;
    let outcome = tokio::select! {
        result = prompt => Ok(result),
        _ = &mut cancel_rx => {
            cancelled = true;
            cancel_session_forms(&session_id);
            Err(())
        }
    };
    let _ = stop_tx.send(());
    // Give the biased pump a moment to drain buffered events (usage, final
    // tool updates) before shutting it down.
    let _ = tokio::time::timeout(std::time::Duration::from_millis(250), pump).await;

    let mut turn_error = None;
    let final_message = match outcome {
        Ok(Ok(message)) => Some(message),
        Ok(Err(error)) => {
            let text = error.to_string();
            turn_error = Some(if text.contains("auth") || text.contains("authentication") {
                RequestError::new(AUTH_REQUIRED, "provider authentication required", Some(json!({})))
            } else {
                RequestError::service_failure(text, None)
            });
            None
        }
        Err(()) => None,
    };

    if let Some(message) = &final_message {
        for update in translate::reasoning_updates(&session_id, message) {
            if let Ok(notification) = serde_json::from_value::<Notification>(update) {
                channel.send(OutboundMessage::Notification(notification));
            }
        }
    }
    let turn = state.lock().expect("acp turn lock").clone();
    if !turn.usage.is_null() {
        let update = translate::session_update(
            &session_id,
            json!({
                "sessionUpdate": "usage_update",
                "used": turn.usage.get("input").and_then(Value::as_i64).unwrap_or_default()
                    + turn.usage.get("output").and_then(Value::as_i64).unwrap_or_default(),
                "size": DEFAULT_CONTEXT_SIZE,
                "cost": { "amount": entry.session.info.cost, "currency": "USD" },
            }),
        );
        if let Ok(notification) = serde_json::from_value::<Notification>(update) {
            channel.send(OutboundMessage::Notification(notification));
        }
    }
    if entry.session.info.title != initial_title {
        let update = translate::session_update(
            &session_id,
            json!({
                "sessionUpdate": "session_info_update",
                "title": entry.session.info.title,
            }),
        );
        if let Ok(notification) = serde_json::from_value::<Notification>(update) {
            channel.send(OutboundMessage::Notification(notification));
        }
    }
    if let Some(database) = &database {
        let _ = entry.session.persist(database);
        let _ = database.put_entity(
            "acp-session-config",
            &session_id,
            &json!({ "model": entry.model, "mode": entry.mode, "cwd": cwd }),
        );
    }
    sessions
        .lock()
        .expect("acp sessions lock")
        .insert(session_id.clone(), entry);
    cancel_signals.lock().expect("acp cancel lock").remove(&session_id);
    if let Some(error) = turn_error {
        return Err(error);
    }
    let terminal = if cancelled { "interrupted" } else { "succeeded" };
    Ok(translate::prompt_response(&turn, terminal, &session_id))
}

fn compact_prompt(
    mut entry: SessionEntry,
    channel: &Channel,
    sessions: &Sessions,
    cancel_signals: &Arc<Mutex<BTreeMap<String, oneshot::Sender<()>>>>,
    database: &Option<Arc<Database>>,
    session_id: &str,
    cwd: &str,
) -> Result<Value, RequestError> {
    let compaction_id = opencode_util::uid("msg");
    let send = |update: Value| {
        if let Ok(notification) = serde_json::from_value::<Notification>(translate::session_update(session_id, update)) {
            channel.send(OutboundMessage::Notification(notification));
        }
    };
    send(json!({
        "sessionUpdate": "compaction_update",
        "compactionId": compaction_id,
        "status": "in_progress",
    }));
    let history = opencode_core::session::history::History {
        messages: entry.session.messages.clone(),
    };
    let compacted = opencode_core::session::compaction::compact_with_events(
        &history,
        10,
        session_id,
        &entry.session.bus,
    );
    entry.session.messages = compacted.messages;
    if !compacted.summary.is_empty() {
        send(json!({
            "sessionUpdate": "compaction_summary_chunk",
            "compactionId": compaction_id,
            "content": { "type": "text", "text": compacted.summary },
        }));
    }
    let summary = if compacted.summary.is_empty() {
        Value::Null
    } else {
        json!([{ "type": "text", "text": compacted.summary }])
    };
    send(json!({
        "sessionUpdate": "compaction_update",
        "compactionId": compaction_id,
        "status": "completed",
        "summary": summary,
    }));
    if let Some(database) = database {
        let _ = entry.session.persist(database);
    }
    sessions
        .lock()
        .expect("acp sessions lock")
        .insert(session_id.to_owned(), entry);
    cancel_signals.lock().expect("acp cancel lock").remove(session_id);
    let _ = cwd;
    Ok(json!({ "stopReason": "end_turn" }))
}

pub async fn bridge_permission(
    channel: &Channel,
    permission: &PermissionService,
    session_id: &str,
    cwd: &str,
    request_id: &str,
    event: &Value,
) {
    let action = event.get("action").and_then(Value::as_str).unwrap_or("tool");
    let metadata = event.get("metadata").cloned().unwrap_or_else(|| json!({}));
    let title = event
        .get("message")
        .and_then(Value::as_str)
        .map(str::to_owned)
        .unwrap_or_else(|| action.to_owned());
    let mut tool_call = tool::pending_tool_call(action, request_id, &metadata, Some(&title), cwd);
    tool_call["status"] = json!("pending");
    let params = json!({
        "sessionId": session_id,
        "toolCall": tool_call,
        "options": [
            { "optionId": "once", "kind": "allow_once", "name": "Allow once" },
            { "optionId": "always", "kind": "allow_always", "name": "Always allow" },
            { "optionId": "reject", "kind": "reject_once", "name": "Reject" },
        ],
    });
    let decision = match channel.request("session/request_permission", params).await {
        Ok(Ok(reply)) => match reply.pointer("/outcome/optionId").and_then(Value::as_str) {
            Some("once") => Reply::Once,
            Some("always") => Reply::Always,
            _ => Reply::Reject,
        },
        _ => Reply::Reject,
    };
    permission.respond_request(session_id, request_id, decision);
}

/// Milliseconds since the epoch → ISO 8601 UTC (no extra dependency).
fn iso8601(millis: i64) -> String {
    let seconds = millis.div_euclid(1000);
    let millis = millis.rem_euclid(1000);
    let days = seconds.div_euclid(86_400);
    let seconds = seconds.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{millis:03}Z",
        seconds / 3600,
        (seconds % 3600) / 60,
        seconds % 60
    )
}

fn civil_from_days(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (year + i64::from(month <= 2), month, day)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::protocol::Request;
    use opencode_plugin::load_builtins;
    use serde_json::json;

    fn request(id: Value, method: &str, params: Option<Value>) -> Request {
        Request {
            jsonrpc: "2.0".to_owned(),
            id,
            method: method.to_owned(),
            params,
        }
    }

    fn agent() -> Agent {
        let mut config = Config::default();
        config.model = "mock/mock".to_owned();
        let host = load_builtins();
        Agent::new(config, host.registry())
    }

    #[tokio::test]
    async fn full_acp_flow() {
        let mut agent = agent();
        let init = agent.handle(&request(json!(1), "initialize", None)).await;
        let init = init.result.unwrap();
        assert_eq!(init["protocolVersion"], 1);
        assert_eq!(init["agentInfo"]["name"], "OpenCode");
        assert_eq!(init["agentCapabilities"]["sessionCapabilities"]["fork"], json!({}));
        assert_eq!(init["authMethods"][0]["id"], AUTH_METHOD_ID);
        assert_eq!(init["_meta"]["steering"]["supported"], true);

        let created = agent
            .handle(&request(json!(2), "session/new", Some(json!({ "cwd": "/tmp" }))))
            .await;
        let created = created.result.unwrap();
        let id = created["sessionId"].as_str().unwrap().to_owned();
        assert!(created["configOptions"].is_array());

        let prompt = agent
            .handle(&request(json!(3), "session/prompt", Some(json!({
                "sessionId": id,
                "prompt": [{ "type": "text", "text": "hello acp" }],
            }))))
            .await;
        assert_eq!(prompt.result.unwrap()["stopReason"], "end_turn");
        let updates = agent
            .notifications
            .iter()
            .filter(|notification| notification.method == "session/update")
            .count();
        assert!(updates >= 1, "expected streamed ACP updates, got {updates}");
        assert!(agent.notifications.iter().all(|notification| {
            notification.method != "session/update"
                || notification
                    .params
                    .as_ref()
                    .and_then(|params| params.get("update"))
                    .and_then(|update| update.get("sessionUpdate"))
                    .and_then(Value::as_str)
                    != Some("agent_message_chunk")
                || notification
                    .params
                    .as_ref()
                    .and_then(|params| params.get("update"))
                    .and_then(|update| update.get("messageId"))
                    .is_some_and(Value::is_string)
        }));
        let streamed_text: String = agent
            .notifications
            .iter()
            .filter(|notification| notification.method == "session/update")
            .filter_map(|notification| {
                notification
                    .params
                    .as_ref()?
                    .get("update")?
                    .get("content")?
                    .get("text")?
                    .as_str()
            })
            .collect();
        assert!(streamed_text.contains("mock: hello acp"), "streamed text was {streamed_text:?}");

        let listed = agent.handle(&request(json!(4), "session/list", None)).await;
        let listed = listed.result.unwrap();
        assert_eq!(listed["sessions"].as_array().unwrap().len(), 1);
        assert_eq!(listed["sessions"][0]["cwd"], "/tmp");
    }

    #[tokio::test]
    async fn session_lifecycle_methods() {
        let mut agent = agent();
        let created = agent
            .handle(&request(json!("new"), "session/new", Some(json!({ "cwd": "/tmp" }))))
            .await;
        let id = created.result.unwrap()["sessionId"].as_str().unwrap().to_owned();

        let authenticated = agent
            .handle(&request(json!(1), "authenticate", Some(json!({ "methodId": AUTH_METHOD_ID }))))
            .await;
        assert!(authenticated.error.is_none());
        let unknown = agent
            .handle(&request(json!(2), "authenticate", Some(json!({ "methodId": "nope" }))))
            .await;
        assert_eq!(unknown.error.unwrap()["code"], -32602);

        let resumed = agent
            .handle(&request(json!(3), "session/resume", Some(json!({
                "sessionId": id,
                "cwd": "/tmp",
                "additionalDirectories": ["/var/tmp"],
            }))))
            .await;
        assert!(resumed.result.unwrap()["configOptions"].is_array());

        let mode = agent
            .handle(&request(json!(4), "session/set_mode", Some(json!({
                "sessionId": id,
                "modeId": "plan",
            }))))
            .await;
        assert!(mode.result.is_some());

        let option = agent
            .handle(&request(json!(5), "session/set_config_option", Some(json!({
                "sessionId": id,
                "configId": "model",
                "value": "mock/mock",
            }))))
            .await;
        assert_eq!(option.result.unwrap()["configOptions"][0]["currentValue"], "mock/mock");

        let forked = agent
            .handle(&request(json!(6), "session/fork", Some(json!({ "sessionId": id, "cwd": "/tmp" }))))
            .await;
        let forked_id = forked.result.unwrap()["sessionId"].as_str().unwrap().to_owned();
        assert_ne!(forked_id, id);

        let closed = agent
            .handle(&request(json!(7), "session/close", Some(json!({ "sessionId": forked_id }))))
            .await;
        assert_eq!(closed.result, Some(json!({})));

        let deleted = agent
            .handle(&request(json!(8), "session/delete", Some(json!({ "sessionId": id }))))
            .await;
        assert_eq!(deleted.result, Some(json!({})));
        let missing = agent
            .handle(&request(json!(9), "session/prompt", Some(json!({
                "sessionId": id,
                "prompt": [{"type":"text","text":"hi"}],
            }))))
            .await;
        assert_eq!(missing.error.unwrap()["code"], -32602);
    }

    #[tokio::test]
    async fn validation_and_prompt_blocks() {
        let mut agent = agent();
        let relative = agent
            .handle(&request(json!(1), "session/new", Some(json!({ "cwd": "relative" }))))
            .await;
        assert_eq!(relative.error.unwrap()["data"]["field"], "cwd");

        let bad_dir = agent
            .handle(&request(json!(2), "session/new", Some(json!({
                "cwd": "/tmp", "additionalDirectories": ["relative/*"],
            }))))
            .await;
        assert_eq!(bad_dir.error.unwrap()["data"]["additionalDirectory"], "relative/*");

        let bad_mcp = agent
            .handle(&request(json!(3), "session/new", Some(json!({
                "cwd": "/tmp", "mcpServers": [{"name":"x","type":"acp"}],
            }))))
            .await;
        assert_eq!(bad_mcp.error.unwrap()["data"]["field"], "mcpServers");

        let created = agent
            .handle(&request(json!(4), "session/new", Some(json!({ "cwd": "/tmp" }))))
            .await;
        let id = created.result.unwrap()["sessionId"].as_str().unwrap().to_owned();
        let prompt = agent
            .handle(&request(json!(5), "session/prompt", Some(json!({
                "sessionId": id,
                "prompt": [
                    { "type": "text", "text": "first" },
                    { "type": "text", "text": "ignored", "annotations": { "audience": ["user"] } },
                    { "type": "text", "text": "second" },
                ],
            }))))
            .await;
        assert!(prompt.result.is_some());
        let streamed: String = agent
            .notifications
            .iter()
            .filter(|n| n.method == "session/update")
            .filter_map(|n| n.params.as_ref()?.get("update")?.get("content")?.get("text")?.as_str())
            .collect();
        assert!(streamed.contains("first"), "{streamed}");
        assert!(streamed.contains("second"), "{streamed}");
        assert!(!streamed.contains("ignored"), "{streamed}");
    }

    #[tokio::test]
    async fn steering_reports_no_running_turn() {
        let mut agent = agent();
        let created = agent
            .handle(&request(json!(1), "session/new", Some(json!({ "cwd": "/tmp" }))))
            .await;
        let id = created.result.unwrap()["sessionId"].as_str().unwrap().to_owned();
        let steered = agent
            .handle(&request(json!(2), "_session/steering", Some(json!({
                "sessionId": id,
                "prompt": [{ "type": "text", "text": "later" }],
            }))))
            .await;
        assert_eq!(steered.result.unwrap()["outcome"], "promptRequired");
    }

    #[test]
    fn iso_timestamps() {
        assert_eq!(iso8601(0), "1970-01-01T00:00:00.000Z");
        assert_eq!(iso8601(1_704_067_200_000), "2024-01-01T00:00:00.000Z");
    }
}
