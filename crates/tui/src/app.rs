//! Full-screen TUI app (`packages/tui/src/app.tsx`).
//! Testable through `ScriptedSource`; `run` uses crossterm for the real terminal.


use crate::event::{key_name, Event, EventSource};
use crate::history::PromptHistory;
use crate::mini::Mini;
use std::io::Write;
use opencode_config::Config;
use opencode_core::session::Session;
use opencode_plugin_abi::Registry;
use opencode_ui::buffer::{Buffer, Rect};
use opencode_ui::keymap::{Action, Keymap};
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
}

type PromptOutcome = (
    opencode_core::Result<opencode_core::session::schema::Message>,
    Session,
);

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
    keymap: Keymap,
}

impl App {
    pub fn new(session: Session, config: Config, registry: Registry) -> Self {
        let theme = Theme::load(&config.theme);
        Self {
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
            status: "ready".to_owned(),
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
            keymap: Keymap::default(),
        }
    }

    fn selection_max(&self) -> usize {
        let len = match self.mode {
            Mode::Sessions => self.session_labels().len(),
            Mode::Models => self.model_labels().len(),
            Mode::Mcp => self.config.mcp.len(),
            _ => usize::MAX,
        };
        len.saturating_sub(1)
    }

    fn session_labels(&self) -> Vec<String> {
        self.sessions
            .iter()
            .map(|session| format!("{}  {}", session.info.id, session.info.title))
            .collect()
    }

    fn model_labels(&self) -> Vec<String> {
        opencode_ai_models()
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
        self.output.push(format!("> {prompt}"));
        self.history.push(&prompt);
        self.status = "thinking".to_owned();

        let mut session = self.session.clone();
        let config = self.config.clone();
        let registry = self.registry.clone();
        let (sender, receiver) = tokio::sync::oneshot::channel();
        tokio::spawn(async move {
            let result = session.prompt(&prompt, &config, &registry, None).await;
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
            Command::Sessions => {
                self.status = "Loading session history…".to_owned();
                let config = self.config.clone();
                let auto = self.session.permission.auto;
                if let Ok(database) = opencode_core::database::Database::open(
                    &opencode_core::database::Database::default_path(),
                ) {
                    self.sessions = database
                        .list_sessions()
                        .unwrap_or_default()
                        .into_iter()
                        .filter_map(|info| {
                            Session::restore_with(&database, &info.id, &config, auto).ok()
                        })
                        .collect();
                }
                self.mode = Mode::Sessions;
                self.selection = 0;
                self.status = "ready".to_owned();
            }
            Command::Models => {
                self.mode = Mode::Models;
                let models = self.model_labels();
                self.selection = models
                    .iter()
                    .position(|model| model == &self.config.model)
                    .unwrap_or(0);
            }
            Command::Mcp => {
                self.mode = Mode::Mcp;
                self.selection = 0;
                self.status = "ready".to_owned();
            }
            Command::New | Command::Clear => {
                let config = self.config.clone();
                let auto = self.session.permission.auto;
                let directory = std::path::PathBuf::from(&self.session.info.location.directory);
                self.session = Session::create_with(&directory, &config, auto);
                self.output = vec![
                    "⌬ OpenCode (Rust)".to_owned(),
                    format!("new session: {}", self.session.info.id),
                ];
                self.status = "ready".to_owned();
                self.mode = Mode::Normal;
            }
            Command::Rename(name) if !name.is_empty() => {
                self.session.update_title(name);
                self.output.push(format!("session renamed: {}", self.session.info.title));
                self.status = "ready".to_owned();
            }
            Command::Rename(_) => self.status = "usage: /rename <name>".to_owned(),
            other => {
                self.status = format!("{other:?} is not implemented in the native TUI yet");
            }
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
            match result {
                Ok(message) => {
                    for line in message.text().lines() {
                        self.output.push(line.to_owned());
                    }
                    self.status = "ready".to_owned();
                }
                Err(error) => self.status = format!("error: {error}"),
            }
            self.scroll = self.output.len().saturating_sub(self.height.saturating_sub(4));
        }
        tokio::task::yield_now().await;
    }

    fn drain_events(&mut self) {
        while let Some(event) = self.session.bus.try_recv() {
            if event.r#type == opencode_core::event::Event::SessionPermissions {
                if let Some(id) = event.data.get("id").and_then(serde_json::Value::as_str) {
                    self.pending_permission = Some(id.to_owned());
                    self.mode = Mode::Permission;
                }
            }
        }
    }

    pub async fn handle_event(&mut self, event: Event) {
        self.drain_events();
        if matches!(event, Event::Tick) {
            self.poll_prompt().await;
            self.drain_events();
            return;
        }
        match event {
            Event::Tick => {}
            Event::Resize(width, height) => {
                self.width = width.max(20);
                self.height = height.max(6);
            }
            Event::Mouse { y, action, .. } => {
                if action == "down" {
                    if self.mode != Mode::Normal {
                        self.selection = y.saturating_sub(2);
                    }
                }
            }
            Event::Key(key) => {
                let action = self.keymap.bind(&key);
                self.handle_action(action).await;
            }
            Event::Char(ch) => {
                if self.mode == Mode::Search {
                    self.insert_char(ch);
                    self.search_query = self.input.clone();
                } else {
                    self.insert_char(ch);
                }
            }
        }
    }

    async fn handle_action(&mut self, action: Action) {
        match action {
            Action::Quit => self.quit = true,
            Action::Palette => {
                self.mode = Mode::Help;
                self.output.extend(crate::commands::HELP.iter().map(|line| (*line).to_owned()));
                self.status = "commands (type / to dispatch)".to_owned();
            }
            Action::Close | Action::Tab => {
                if self.mode == Mode::Permission {
                    if let Some(id) = self.pending_permission.take() {
                        self.session.permission.respond(&id, false);
                    }
                }
                self.mode = Mode::Normal;
            }
            Action::Submit => match self.mode {
                Mode::Normal => self.submit().await,
                Mode::Sessions => {
                    let labels = self.session_labels();
                    if let Some(session) = self.sessions.get(self.selection).cloned() {
                        self.session = session;
                        self.output.push(format!("switched to {}", self.session.info.id));
                    } else if labels.is_empty() {
                        self.status = "no sessions".to_owned();
                    }
                    self.mode = Mode::Normal;
                }
                Mode::Models => {
                    let models = self.model_labels();
                    if let Some(model) = models.get(self.selection) {
                        self.config.model = model.clone();
                        self.output.push(format!("model: {}", self.config.model));
                    }
                    self.mode = Mode::Normal;
                }
                Mode::Permission => {
                    if let Some(id) = self.pending_permission.take() {
                        self.session.permission.respond(&id, true);
                        self.output.push(format!("approved {id}"));
                    } else if let Some((permission, pattern)) = self.permissions.pop() {
                        self.output.push(format!("approved {permission}:{pattern}"));
                    }
                    self.mode = Mode::Normal;
                }
                Mode::Search => {
                    self.status = format!("search: {}", self.search_query);
                    self.mode = Mode::Normal;
                }
                _ => self.mode = Mode::Normal,
            },
            Action::Up => {
                match self.mode {
                    Mode::Normal => {
                        if let Some(previous) = self.history.previous() {
                            self.input = previous;
                            self.cursor = self.input.len();
                        }
                    }
                    Mode::Mini => {}
                    _ => self.selection = self.selection.saturating_sub(1),
                }
            }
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
            Action::Home => self.cursor = 0,
            Action::End => self.cursor = self.input.len(),
            Action::Backspace => self.delete_before(),
            Action::Delete => {
                if self.cursor < self.input.len() {
                    self.input.remove(self.cursor);
                }
            }
            Action::Newline => self.insert_char('\n'),
            Action::Sessions => {
                self.status = "Loading session history…".to_owned();
                let config = self.config.clone();
                let auto = self.session.permission.auto;
                if let Ok(database) = opencode_core::database::Database::open(&opencode_core::database::Database::default_path()) {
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
            Action::Models => {
                self.mode = Mode::Models;
                let models = self.model_labels();
                self.selection = models
                    .iter()
                    .position(|model| model == &self.config.model)
                    .unwrap_or(0);
            }
            Action::Help => self.mode = Mode::Help,
            Action::Diff => {
                self.diff = opencode_core::vcs::Vcs::default().diff(&std::path::Path::new("."));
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
            Action::Theme => {
                let names = opencode_ui::theme::Theme::names();
                let current = names.iter().position(|name| *name == self.config.theme).unwrap_or(0);
                let next = names[(current + 1) % names.len()];
                self.config.theme = next.to_owned();
                self.theme = opencode_ui::theme::Theme::load(next);
                self.status = format!("theme: {next}");
            }
            Action::Mini => self.mode = Mode::Mini,
            Action::Mcp => self.mode = Mode::Mcp,
            Action::DeleteToStart => {
                self.input.truncate(0);
                self.cursor = 0;
            }
            Action::MouseClick | Action::Approve | Action::Reject | Action::Unknown => {}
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
        let content_height = area.height.saturating_sub(2);

        if self.mode == Mode::Mini {
            Mini::new(self.output.clone()).render(buffer, Rect::new(0, 0, self.width, content_height), &self.theme);
        } else if self.mode == Mode::Diff {
            DiffView::new(&self.diff).render(buffer, Rect::new(0, 0, self.width, content_height));
        } else {
            let visible: Vec<&str> = self.output.iter().skip(self.scroll).take(content_height).map(String::as_str).collect();
            Markdown::new(&visible.join("\n")).render(buffer, Rect::new(0, 0, self.width, content_height));
        }

        if self.mode == Mode::Normal || self.mode == Mode::Search {
            let prompt_line = format!("> {}", self.input);
            buffer.write(0, content_height, &prompt_line, Style::default().fg(self.theme.accent));
            let cursor_x = self.input[..self.cursor.min(self.input.len())].chars().count() + 2;
            if cursor_x < self.width {
                buffer.put(cursor_x, content_height, '▏', Style::default().fg(self.theme.primary));
            }
        }

        Self::apply_links(buffer);

        StatusBar::new(
            &format!(" {} │ {} │ {} ", self.session.info.title, self.config.model, self.status),
            &format!("ctrl+c quit │ {}", self.theme.name),
        )
        .render(buffer, Rect::new(0, area.height - 1, self.width, 1));

        match self.mode {
            Mode::Sessions => {
                let labels = self.session_labels();
                let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                List::new(refs).selected(self.selection).render(
                    buffer,
                    Rect::new(4, 3, self.width.saturating_sub(8), content_height.saturating_sub(4)),
                );
            }
            Mode::Models => {
                let labels = self.model_labels();
                let refs: Vec<&str> = labels.iter().map(String::as_str).collect();
                List::new(refs).selected(self.selection).render(
                    buffer,
                    Rect::new(4, 3, self.width.saturating_sub(8), content_height.saturating_sub(4)),
                );
            }
            Mode::Help => {
                Dialog::new("help")
                    .body(vec![
                        "enter  submit prompt",
                        "ctrl+p sessions    ctrl+m models",
                        "ctrl+d diff        ctrl+h help",
                        "ctrl+f search      tab close",
                        "ctrl+c quit      /restart restart service",
                    ])
                    .footer("esc: close")
                    .render(buffer, Rect::new(4, 3, self.width.saturating_sub(8), 10));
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
                Dialog::new("permission")
                    .body(vec![&pending, "enter: approve  esc: reject"])
                    .footer("enter: approve")
                    .render(buffer, Rect::new(4, 3, self.width.saturating_sub(8), 8));
            }
            Mode::Diff => {
                buffer.write(0, content_height, "diff review │ esc: close", Style::default().fg(self.theme.accent));
            }
            Mode::Search => {
                buffer.write(0, content_height, &format!("> {}", self.input), Style::default().fg(self.theme.accent));
            }
            Mode::Normal | Mode::Mini => {}
            Mode::Mcp => {}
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
        use crossterm::terminal::{
            self, EnterAlternateScreen, LeaveAlternateScreen,
        };
        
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

fn opencode_ai_models() -> Vec<String> {
    opencode_config::Config::default()
        .plugin
        .iter()
        .map(|name| format!("plugin/{name}"))
        .chain([
            "anthropic/claude-sonnet-4-5".to_owned(),
            "openai/gpt-5".to_owned(),
            "gemini/gemini-2.5-pro".to_owned(),
            "mock/mock".to_owned(),
        ])
        .collect()
}

/// Map a crossterm event into the TUI event type.
pub fn from_crossterm(event: crossterm::event::Event) -> Event {
    use crossterm::event::Event as CEvent;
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
        CEvent::Mouse(mouse) => Event::Mouse {
            x: mouse.column as usize,
            y: mouse.row as usize,
            action: format!("{:?}", mouse.kind),
        },
        _ => Event::Tick,
    }
}
