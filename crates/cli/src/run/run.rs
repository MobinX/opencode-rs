//! Port of `packages/cli/src/run/run.ts`.

use crate::framework::spec::Parsed;
use opencode_config::Config;
use opencode_core::{session::Session, tool, Result};
use opencode_plugin::load_builtins;
use opencode_plugin_abi::Registry;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Clone)]
pub struct Options {
    pub directory: PathBuf,
    pub config: Config,
    pub registry: Registry,
    pub host_ids: Vec<String>,
    pub flags: BTreeMap<String, String>,
    pub positional: Vec<String>,
}

impl Options {
    pub async fn from_parsed(parsed: &Parsed) -> Self {
        let directory = parsed
            .positional
            .first()
            .filter(|_| parsed.flags.contains_key("directory"))
            .map(PathBuf::from)
            .or_else(|| parsed.flags.get("directory").map(PathBuf::from))
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
        let no_plugins = parsed.flags.get("no-plugins").map(String::as_str) == Some("true");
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
            flags: parsed.flags.clone(),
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
    let session = Session::create(&options.directory);
    let mut app = opencode_tui::App::new(session, options.config.clone(), options.registry.clone());
    app.run(opencode_tui::TerminalSource).await?;
    Ok(())
}

/// `run` command: one prompt, streamed to stdout, then exit.
pub async fn noninteractive(options: &Options) -> Result<()> {
    let prompt = options.prompt_text();
    if prompt.is_empty() {
        println!("usage: opencode run <prompt>");
        return Ok(());
    }
    let mut session = Session::create(&options.directory);
    let sink: Arc<dyn Fn(&str) + Send + Sync> = Arc::new(|delta| {
        print!("{delta}");
        let _ = std::io::Write::flush(&mut std::io::stdout());
    });
    session
        .prompt(&prompt, &options.config, &options.registry, Some(sink))
        .await?;
    println!();
    Ok(())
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
