//! Slash-command registry — mirrors the `slash: { name, aliases }` declarations
//! in `packages/tui/src/app.tsx` and `routes/session/index.tsx`.

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Sessions,
    New,
    Clear,
    Open,
    Models,
    Agents,
    Usage,
    Mcp,
    Variants,
    Speed,
    Connect,
    Highlights,
    Settings,
    Status,
    Update,
    Pair,
    Restart,
    Reload,
    Debug,
    Themes,
    Help,
    Exit,
    Rename(String),
    Timeline,
    Find,
    Fork,
    Compact,
    Undo,
    Redo,
    Copy,
    Export,
}

/// Exact TS aliases, including the short aliases declared on each command.
pub fn resolve(input: &str) -> Option<Command> {
    let text = input.trim();
    let (head, rest) = match text.split_once(char::is_whitespace) {
        Some((head, rest)) => (head, rest.trim()),
        None => (text, ""),
    };
    let command = match head.to_ascii_lowercase().as_str() {
        "/sessions" | "/resume" | "/continue" => Command::Sessions,
        "/new" => Command::New,
        "/clear" => Command::Clear,
        "/open" | "/projects" | "/project" => Command::Open,
        "/models" => Command::Models,
        "/agents" => Command::Agents,
        "/usage" => Command::Usage,
        "/mcps" => Command::Mcp,
        "/variants" | "/thinking" | "/effort" => Command::Variants,
        "/speed" | "/fast" => Command::Speed,
        "/connect" | "/login" | "/auth" => Command::Connect,
        "/highlights" => Command::Highlights,
        "/settings" => Command::Settings,
        "/status" => Command::Status,
        "/update" => Command::Update,
        "/pair" | "/web" => Command::Pair,
        "/restart" => Command::Restart,
        "/reload" => Command::Reload,
        "/debug" => Command::Debug,
        "/themes" => Command::Themes,
        "/help" => Command::Help,
        "/exit" | "/quit" | "/q" => Command::Exit,
        "/rename" => Command::Rename(rest.to_owned()),
        "/timeline" => Command::Timeline,
        "/find" => Command::Find,
        "/fork" => Command::Fork,
        "/compact" => Command::Compact,
        "/undo" => Command::Undo,
        "/redo" => Command::Redo,
        "/copy" => Command::Copy,
        "/export" => Command::Export,
        _ => return None,
    };
    Some(command)
}

/// Text shown for `/help`, grouped as in the TS command palette.
pub const HELP: &[&str] = &[
    "Session: /sessions (/resume, /continue), /new, /clear, /rename <name>, /fork, /compact, /timeline, /find, /undo, /redo, /copy, /export",
    "Navigate: /open (/projects, /project), /models, /agents, /mcps, /variants (/thinking, /effort), /themes, /highlights",
    "Account: /connect (/login, /auth), /usage, /status, /pair (/web), /settings, /update, /reload, /restart, /debug",
    "Other: /help, /exit (/quit, /q)",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_ts_names_and_aliases() {
        assert_eq!(resolve("/resume"), Some(Command::Sessions));
        assert_eq!(resolve("/thinking"), Some(Command::Variants));
        assert_eq!(resolve("/quit"), Some(Command::Exit));
        assert_eq!(resolve("  /rename  my session "), Some(Command::Rename("my session".to_owned())));
        assert_eq!(resolve("write a real prompt"), None);
    }
}
