//! Port of `packages/cli/src/run/run.ts`.

use crate::framework::spec::Parsed;
use opencode_config::Config;
use opencode_core::{session::Session, tool, Result};
use opencode_plugin::load_builtins;
use opencode_plugin_abi::Registry;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

#[derive(Clone)]
pub struct Options {
    pub directory: PathBuf,
    pub config: Config,
    pub registry: Registry,
    pub host_ids: Vec<String>,
    /// TS: `input.auto || input.yolo || input.dangerouslySkipPermissions`.
    pub auto: bool,
    pub flags: BTreeMap<String, String>,
    /// Occurrences of repeatable value flags (e.g. `--file`), in order.
    pub multi: BTreeMap<String, Vec<String>>,
    pub positional: Vec<String>,
}

impl Options {
    pub async fn from_parsed(parsed: &Parsed) -> Self {
        // TS: a bare positional argument is the project directory.
        let directory = parsed
            .positional
            .first()
            .map(PathBuf::from)
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        let no_plugins = parsed.flags.get("no-plugins").map(String::as_str) == Some("true");
        let auto = ["auto", "yolo", "dangerously-skip-permissions"]
            .iter()
            .any(|name| parsed.flags.get(*name).map(String::as_str) == Some("true"));
        let mut config = Config::load(&directory);
        if parsed.flags.get("mock").map(String::as_str) == Some("true") {
            config.model = "mock/mock".to_owned();
        }
        if let Some(model) = parsed.flags.get("model") {
            config.model = model.clone();
        }
        let host = if no_plugins {
            opencode_plugin_abi::Host::new()
        } else {
            load_builtins()
        };
        let host_ids = host.ids().into_iter().map(str::to_owned).collect();
        let registry = host.registry();
        let context = tool::Context {
            cwd: directory.clone(),
            session_id: String::new(),
            config: config.clone(),
        };
        let mut tools = tool::create_registry(&context).await;
        for name in registry.names() {
            if let Some(tool) = registry.get(&name) {
                tools.register(tool);
            }
        }
        Self {
            directory,
            config,
            registry: tools,
            host_ids,
            auto,
            flags: parsed.flags.clone(),
            multi: parsed.multi.clone(),
            positional: parsed.positional.clone(),
        }
    }

    pub fn prompt_text(&self) -> String {
        self.flags
            .get("prompt")
            .cloned()
            .unwrap_or_else(|| self.positional.join(" "))
    }
}

/// Default command: open the TUI.
pub async fn interactive(options: &Options) -> Result<()> {
    let directory = worktree_directory(options)?;
    let config = if directory == options.directory {
        options.config.clone()
    } else {
        Config::load(&directory)
    };

    let standalone = options.flags.get("standalone").map(String::as_str) == Some("true");
    let requested = options.flags.get("server").cloned();
    if standalone && requested.is_some() {
        return Err(opencode_core::Error::Usage(
            "--server and --standalone cannot be combined".to_owned(),
        ));
    }

    // `--standalone` starts a private server for this TUI process; `--server`
    // attaches to one elsewhere. Both modes use the typed protocol client for
    // session, model and prompt operations instead of the in-process engine.
    let mut auth = None;
    let endpoint = if standalone {
        let server = Arc::new(opencode_server::Server::new(config.clone(), options.registry.clone()));
        let password = server.store.lock().expect("store lock poisoned").password.clone();
        auth = password.map(|password| ("opencode".to_owned(), password));
        let (address, listener) = server.bind(0).await?;
        let task = server.clone();
        tokio::spawn(async move {
            let _ = task.listen_bound(listener).await;
        });
        Some(format!("http://{address}"))
    } else {
        if let Ok(password) = std::env::var("OPENCODE_SERVER_PASSWORD") {
            if !password.is_empty() {
                auth = Some(("opencode".to_owned(), password));
            }
        }
        requested
    };
    if let Some(endpoint) = endpoint {
        return interactive_remote(options, &directory, &config, endpoint, auth).await;
    }

    // TS `default.ts`: `--continue` resumes the last session and `--session`
    // adopts the given id (creating it when it does not exist).
    let database = opencode_core::database::Database::open(
        &opencode_core::database::Database::default_path(),
    )?;
    let session = if let Some(id) = options.flags.get("session").cloned() {
        Session::restore_with(&database, &id, &config, options.auto).unwrap_or_else(|_| {
            let mut created = Session::create_with(&directory, &config, options.auto);
            created.info.id = id;
            created
        })
    } else if options.flags.contains_key("continue") {
        Session::open_or_create_with(&directory, &database, &config, options.auto)?
    } else {
        Session::create_with(&directory, &config, options.auto)
    };
    let _ = session.persist(&database);

    let mut app = opencode_tui::App::new(session, config, options.registry.clone());
    app.run(opencode_tui::TerminalSource).await?;
    Ok(())
}

/// Server-backed TUI startup (TS `default.ts` resolves a server before `run`).
async fn interactive_remote(
    options: &Options,
    directory: &Path,
    config: &Config,
    endpoint: String,
    auth: Option<(String, String)>,
) -> Result<()> {
    use opencode_tui::remote::Remote;

    fn usage(error: String) -> opencode_core::Error {
        opencode_core::Error::Usage(error)
    }

    let remote = Remote::with_auth(endpoint, auth.clone());
    if !remote.config_ok().await {
        return Err(opencode_core::Error::Usage(format!(
            "could not reach server at {}",
            remote.endpoint
        )));
    }

    let new_session = serde_json::json!({
        "location": { "directory": directory.to_string_lossy() },
        "agent": "build",
        "model": config.model,
    });
    let info = if let Some(id) = options.flags.get("session").cloned() {
        // TS: an unknown --session ID becomes the ID the first prompt creates.
        match remote.get_session(&id).await {
            Ok(info) => info,
            Err(_) => {
                let mut body = new_session.clone();
                body["id"] = serde_json::Value::String(id);
                remote.create_session(body).await.map_err(usage)?
            }
        }
    } else if options.flags.contains_key("continue") {
        let mut sessions: Vec<_> = remote
            .list_sessions()
            .await
            .map_err(usage)?
            .into_iter()
            .filter(|session| {
                session.parent_id.is_none() && session.location.directory == directory.to_string_lossy().as_ref()
            })
            .collect();
        sessions.sort_by_key(|session| session.time.updated);
        match sessions.pop() {
            Some(info) => info,
            None => remote.create_session(new_session).await.map_err(usage)?,
        }
    } else {
        remote.create_session(new_session).await.map_err(usage)?
    };

    let mut session = Remote::session_from_info(info, config, options.auto);
    if let Ok(messages) = remote.messages(&session.info.id).await {
        session.messages = messages;
    }
    let mut app = opencode_tui::App::new_remote_with_auth(
        session,
        config.clone(),
        options.registry.clone(),
        remote.endpoint.clone(),
        auth,
    );
    app.start_remote().await;
    if let Some(prompt) = options.flags.get("prompt").cloned() {
        if !prompt.trim().is_empty() {
            app.input = prompt;
            app.submit().await;
        }
    }
    app.run(opencode_tui::TerminalSource).await?;
    Ok(())
}

/// `run --worktree[=name]` creates an isolated git worktree and returns its path.
fn worktree_directory(options: &Options) -> Result<PathBuf> {
    let Some(value) = options.flags.get("worktree") else {
        return Ok(options.directory.clone());
    };
    let name = if value.is_empty() || value == "true" {
        format!("wt-{}", opencode_util::uid("t"))
    } else {
        value.clone()
    };
    let target = options
        .directory
        .parent()
        .unwrap_or(&options.directory)
        .join(&name);
    let output = std::process::Command::new("git")
        .args(["worktree", "add", "-b", &name])
        .arg(&target)
        .current_dir(&options.directory)
        .output()
        .map_err(|error| opencode_core::Error::Usage(format!("worktree failed: {error}")))?;
    if !output.status.success() {
        return Err(opencode_core::Error::Usage(format!(
            "worktree failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(target)
}

/// `run` command: one prompt, streamed to stdout, then exit.
pub async fn noninteractive(options: &Options) -> Result<()> {
    let format = options.flags.get("format").map(String::as_str).unwrap_or("default");
    if format != "default" && format != "json" {
        return Err(opencode_core::Error::Usage(format!("Invalid value for --format: {format} (choices: default, json)")));
    }
    let json = format == "json";
    // TS: `Error: You must provide a message` (as a json error row with --format json).
    let prompt = options.prompt_text();
    if prompt.is_empty() {
        if json {
            println!(
                "{}",
                serde_json::json!({
                    "type": "error",
                    "timestamp": opencode_util::now_ms(),
                    "sessionID": "",
                    "error": { "type": "unknown", "message": "You must provide a message" },
                })
            );
        } else {
            eprintln!("Error: You must provide a message");
        }
        std::process::exit(1);
    }
    // TS: `--fork requires --continue or --session`.
    let resume = options.flags.contains_key("continue")
        || options.flags.contains_key("session");
    if options.flags.contains_key("fork") && !resume {
        return Err(opencode_core::Error::Usage("--fork requires --continue or --session".to_owned()));
    }
    let agent = match options.flags.get("agent") {
        Some(name) => {
            const AGENTS: &[&str] = &["build", "plan", "general"];
            if !AGENTS.contains(&name.as_str()) {
                return Err(opencode_core::Error::Usage(format!("Agent not found: \"{name}\"")));
            }
            name.clone()
        }
        None => "build".to_owned(),
    };

    let directory = worktree_directory(options)?;
    let database = opencode_core::database::Database::open(
        &opencode_core::database::Database::default_path(),
    )?;
    let mut session = if let Some(id) = options.flags.get("session").cloned() {
        // TS: continue the session, or create it (adopting the given id) if absent.
        Session::restore_with(&database, &id, &options.config, options.auto).unwrap_or_else(|_| {
            let mut created = Session::create_with(&directory, &options.config, options.auto);
            created.info.id = id;
            created
        })
    } else if options.flags.contains_key("continue") {
        Session::open_or_create_with(&directory, &database, &options.config, options.auto)?
    } else {
        Session::create_with(&directory, &options.config, options.auto)
    };
    if options.flags.contains_key("fork") {
        // Fork: a fresh session carrying over the conversation, parented to the source.
        let source = session.clone();
        let mut forked = Session::create_with(&options.directory, &options.config, options.auto);
        forked.info.parent_id = Some(source.info.id.clone());
        forked.info.title = source.info.title.clone();
        forked.info.title_fixed = source.info.title_fixed;
        forked.messages = source.messages.clone();
        session = forked;
    }
    if let Some(title) = options.flags.get("title") {
        session.update_title(title.clone());
    }
    // Persist the session row up front (TS registers the session before prompting),
    // so resumed ids are durable even if the run fails.
    session.persist(&database)?;

    // TS `noninteractive.ts` subscribes to `permission.asked` and answers it:
    // `once` under --auto/yolo/skip, otherwise `reject` with feedback. Without
    // this, a non-interactive run with an ask rule waits for the 3600s timeout.
    let permission_watcher = {
        let session = session.clone();
        let session_id = session.info.id.clone();
        let auto = options.auto;
        tokio::spawn(async move {
            let mut receiver = session.bus.subscribe();
            while let Ok(payload) = receiver.recv().await {
                if payload.r#type != opencode_core::event::Event::SessionPermissions {
                    continue;
                }
                let Some(id) = payload
                    .data
                    .get("id")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned)
                else {
                    continue;
                };
                let action = payload
                    .data
                    .get("action")
                    .and_then(serde_json::Value::as_str)
                    .unwrap_or("tool");
                if !auto {
                    eprintln!("! permission requested: {action}; auto-rejecting");
                }
                session.permission.respond_request(
                    &session_id,
                    &id,
                    if auto {
                        opencode_core::permission::Reply::Once
                    } else {
                        opencode_core::permission::Reply::Reject
                    },
                );
            }
        })
    };

    let files = options.multi.get("file").cloned().unwrap_or_default();
    let (prompt_text, attachments) = attachments::inline(&directory, &prompt, &files)?;

    // Kept alive until the end of the function; Drop aborts the emitter task.
    let _emitter;
    let sink: Option<Arc<dyn Fn(&str) + Send + Sync>> = if json {
        // --format json streams part rows instead of raw text deltas.
        _emitter = json_events::Emitter::start(session.bus.clone(), session.info.id.clone());
        None
    } else {
        Some(Arc::new(|delta: &str| {
            print!("{delta}");
            let _ = std::io::Write::flush(&mut std::io::stdout());
        }))
    };
    let result = session
        .prompt_with_agent(&agent, &prompt_text, Some(attachments), &options.config, &options.registry, sink)
        .await;
    permission_watcher.abort();
    session.persist(&database)?;
    match result {
        Ok(_) if json => Ok(()),
        Ok(_) => {
            println!();
            Ok(())
        }
        Err(error) => {
            if json {
                println!(
                    "{}",
                    serde_json::json!({
                        "type": "error",
                        "timestamp": opencode_util::now_ms(),
                        "sessionID": session.info.id,
                        "error": { "type": "unknown", "message": error.to_string() },
                    })
                );
            }
            Err(error)
        }
    }
}

/// `--file` handling: text files are inlined into the prompt (TS reads text
/// attachments into the message); every attachment is recorded on the stored
/// user message as `{ type: "file", url, filename, mime }`.
mod attachments {
    use super::*;

    fn mime_of(path: &std::path::Path) -> String {
        match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
            "txt" | "md" | "rs" | "py" | "js" | "ts" | "json" | "toml" | "yaml" | "yml"
            | "sh" | "html" | "css" | "csv" | "log" => "text/plain".to_owned(),
            "png" => "image/png".to_owned(),
            "jpg" | "jpeg" => "image/jpeg".to_owned(),
            "gif" => "image/gif".to_owned(),
            "webp" => "image/webp".to_owned(),
            "pdf" => "application/pdf".to_owned(),
            _ => "application/octet-stream".to_owned(),
        }
    }

    pub fn inline(
        directory: &Path,
        prompt: &str,
        files: &[String],
    ) -> Result<(String, Vec<serde_json::Value>)> {
        let mut text = prompt.to_owned();
        let mut records = Vec::new();
        for entry in files {
            let path = if std::path::Path::new(entry).is_absolute() {
                PathBuf::from(entry)
            } else {
                directory.join(entry)
            };
            let mime = mime_of(&path);
            let filename = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| entry.clone());
            let url = format!("file://{}", path.display());
            records.push(serde_json::json!({
                "type": "file",
                "url": url,
                "filename": filename,
                "mime": mime,
            }));
            let bytes = std::fs::read(&path).map_err(|error| {
                opencode_core::Error::Usage(format!("Failed to read --file {entry}: {error}"))
            })?;
            // Text attachments are readable by the model only if inlined.
            let is_text = mime == "text/plain"
                || std::str::from_utf8(&bytes).is_ok();
            if is_text {
                let body = String::from_utf8_lossy(&bytes);
                text.push_str(&format!("\n\n--- file: {filename} ---\n{body}\n--- end of {filename} ---"));
            } else {
                text.push_str(&format!("\n\n[attached binary file: {filename} ({mime})]"));
            }
        }
        Ok((text, records))
    }
}

/// `--format json` output: mirrors the TS CLI's part rows — one JSON line per
/// part update, `{"type": ..., "timestamp": ..., "sessionID": ..., "part": ...}`.
mod json_events {
    use super::*;
    use opencode_core::event::{Event, Payload};
    use serde_json::Value;

    pub struct Emitter {
        handle: tokio::task::JoinHandle<()>,
    }

    impl Emitter {
        pub fn start(bus: opencode_core::bus::Bus, session_id: String) -> Self {
            let mut receiver = bus.subscribe();
            // Per-text-ordinal accumulation and timing, like TS part updates.
            let mut text = std::collections::BTreeMap::<usize, (String, i64)>::new();
            let handle = tokio::spawn(async move {
                loop {
                    let Ok(payload) = receiver.recv().await else { break };
                    let Payload { r#type: event, data } = payload;
                    let row = match event {
                        Event::SessionStepStarted => Some((
                            "step_start",
                            serde_json::json!({
                                "id": opencode_util::uid("prt"),
                                "sessionID": data.get("sessionID"),
                                "messageID": data.get("assistantMessageID"),
                                "type": "step-start",
                            }),
                        )),
                        Event::SessionTextStarted | Event::SessionTextDelta => {
                            let ordinal = data.get("ordinal").and_then(Value::as_u64).unwrap_or(0) as usize;
                            let amid = data.get("assistantMessageID").and_then(Value::as_str).unwrap_or("");
                            let delta = data.get("delta").and_then(Value::as_str).unwrap_or("");
                            let entry = text.entry(ordinal).or_insert_with(|| (String::new(), opencode_util::now_ms() as i64));
                            entry.0.push_str(delta);
                            let now = opencode_util::now_ms() as i64;
                            let part_id = format!(
                                "prt_{}_text-{ordinal}",
                                amid.strip_prefix("msg_").unwrap_or(amid)
                            );
                            Some((
                                "text",
                                serde_json::json!({
                                    "id": part_id,
                                    "sessionID": data.get("sessionID"),
                                    "messageID": amid,
                                    "type": "text",
                                    "text": entry.0,
                                    "time": { "start": entry.1, "end": now },
                                }),
                            ))
                        }
                        Event::SessionToolCalled => Some((
                            "tool",
                            serde_json::json!({
                                "id": opencode_util::uid("prt"),
                                "sessionID": data.get("sessionID"),
                                "messageID": data.get("assistantMessageID"),
                                "type": "tool",
                                "callID": data.get("id"),
                                "state": { "status": "pending", "input": data.get("input") },
                            }),
                        )),
                        Event::SessionStepEnded => Some((
                            "step_finish",
                            serde_json::json!({
                                "id": opencode_util::uid("prt"),
                                "sessionID": data.get("sessionID"),
                                "messageID": data.get("assistantMessageID"),
                                "type": "step-finish",
                                "reason": data.get("finish"),
                                "cost": data.get("cost"),
                                "tokens": data.get("tokens"),
                            }),
                        )),
                        _ => None,
                    };
                    if let Some((kind, part)) = row {
                        println!(
                            "{}",
                            serde_json::json!({
                                "type": kind,
                                "timestamp": opencode_util::now_ms(),
                                "sessionID": part.get("sessionID").cloned().unwrap_or(Value::Null),
                                "part": part,
                            })
                        );
                        let _ = std::io::Write::flush(&mut std::io::stdout());
                        let _ = session_id;
                    }
                }
            });
            Self { handle }
        }
    }

    impl Drop for Emitter {
        fn drop(&mut self) {
            self.handle.abort();
        }
    }
}


impl Options {
    pub fn credentials(&self) -> opencode_core::credential::Service {
        opencode_core::credential::Service::default()
    }

    pub fn oauth(&self) -> std::sync::Arc<opencode_core::oauth::device::Service> {
        std::sync::Arc::new(opencode_core::oauth::device::Service::new(std::sync::Arc::new(
            self.credentials().chain(),
        )))
    }
}
