//! Port of the opencode v2.2.0 system-prompt assembly (TS `session/prompt.ts`
//! + `session/context.ts` + the `opencode.prompt.identity` / `opencode.tools`
//! plugins).
//!
//! The system prompt is an ordered list of 4 text parts joined with `"\n"`:
//! P1 static harness template (with tool-guidance bullets), P2 `# Your Model`,
//! P3 combined instruction text (AGENTS.md instructions, then date + env
//! builtins joined `"\n\n"`), P4 worktree note. No trailing newline at EOF.
//!
//! The opencode.ai free-tier gate rejects requests whose system prompt lacks
//! the TS `<env>` block, so this shape is required for the free provider.

use opencode_util::paths;
use std::path::{Path, PathBuf};

const P1_TEMPLATE: &str = r#"You are an AI agent running in OpenCode, a coding agent harness. Help the user accomplish their goals using the tools you have available.

# Harness
- Responses are rendered as GitHub-flavored Markdown.
- `<system-reminder>` blocks are harness instructions, not user-authored content. Read and follow them.
- Prefer parallelizing independent tool calls.
${OPENCODE_TOOL_GUIDANCE}

# Communication
- Use clear file paths when referring to files.
- Keep responses clear and concise, and avoid unnecessary technical jargon.

# Working in codebases
- Keep changes consistent with the structure, naming, style, and patterns of the surrounding code.
- Treat unfamiliar files or changes as potential user work and investigate before deleting or overwriting them.
"#;

const GUIDANCE_PLACEHOLDER: &str = "${OPENCODE_TOOL_GUIDANCE}";

// Guidance bullets, included conditionally by direct-tool name.
const BULLET_SHELL_1: &str = "- Prefer dedicated tools over shell commands; fall back to the shell when a tool cannot do what you need.";
const BULLET_SHELL_2: &str = "- Do not chain shell commands with separators like `echo \"====\";` or `printf '---'`; the output becomes noisy in a way that makes the user's side of the conversation worse.";
const BULLET_WRITE: &str = "- Use the write tool to create files or completely replace their content. Prefer using the edit tool for targeted changes.";
const BULLET_EDIT: &str = "- Use the edit tool for targeted changes to existing text files. It replaces the exact text in `oldString` with `newString`, and the values must differ. By default, `oldString` must occur exactly once. If it occurs multiple times, include more surrounding context to make it unique or set `replaceAll` to true to replace every occurrence.";

const WORKTREE_NOTE: &str = "When you create a worktree outside the current working directory and intend to use it as your primary working directory, consider using `execute` to call `tools.opencode.session_move` and make the worktree the session's working directory.";

const TMP_DIR: &str = "/tmp/opencode";

/// Build the full system prompt (P1–P4 joined with `"\n"`).
pub fn build(
    directory: &Path,
    provider_id: &str,
    model_id: &str,
    model_name: &str,
    tool_names: &[String],
) -> String {
    let parts = [
        p1_static(tool_names),
        p2_model(provider_id, model_id, model_name),
        p3_initial(directory),
        WORKTREE_NOTE.to_owned(),
    ];
    parts.join("\n")
}

/// P1 — static template with the tool-guidance bullets substituted in.
fn p1_static(tool_names: &[String]) -> String {
    let has = |name: &str| tool_names.iter().any(|tool| tool == name);
    let mut bullets: Vec<&str> = Vec::new();
    if has("shell") {
        bullets.push(BULLET_SHELL_1);
        bullets.push(BULLET_SHELL_2);
    }
    if has("write") {
        bullets.push(BULLET_WRITE);
    }
    if has("edit") {
        bullets.push(BULLET_EDIT);
    }
    P1_TEMPLATE.replace(GUIDANCE_PLACEHOLDER, &bullets.join("\n"))
}

/// P2 — `# Your Model` identity block (plugin `opencode.prompt.identity`).
fn p2_model(provider_id: &str, model_id: &str, model_name: &str) -> String {
    [
        "# Your Model".to_owned(),
        format!("- Name: {model_name}"),
        format!("- Provider ID: {provider_id}"),
        format!("- Model ID: {model_id}"),
    ]
    .join("\n")
}

/// P3 — combined instruction text: AGENTS.md instructions, then the builtins
/// entry (`Today's date` + env block joined `"\n\n"`), entries joined `"\n\n"`.
fn p3_initial(directory: &Path) -> String {
    let mut entries: Vec<String> = Vec::new();
    if let Some(instructions) = instructions_text(directory) {
        entries.push(instructions);
    }
    entries.push(builtins_text(directory));
    entries.join("\n\n")
}

/// Builtins: `Today's date: <toDateString()>` + the `<env>` block.
fn builtins_text(directory: &Path) -> String {
    let date_text = format!("Today's date: {}", to_date_string());
    let mut env_lines = vec![
        "Here is some useful information about the environment you are running in:".to_owned(),
        "<env>".to_owned(),
        format!("  Working directory: {}", directory.display()),
    ];
    let root = workspace_root(directory);
    env_lines.push(format!("  Workspace root folder: {}", root.display()));
    let is_git = root.join(".git").exists();
    env_lines.push(format!("  Is directory a git repo: {}", if is_git { "yes" } else { "no" }));
    env_lines.push("  Platform: linux".to_owned());
    env_lines.push(format!(
        "  Prefer {TMP_DIR} over generic system temporary directories such as /tmp; it is pre-created and approved for external access."
    ));
    env_lines.push("</env>".to_owned());
    format!("{date_text}\n\n{}", env_lines.join("\n"))
}

/// `new Date().toDateString()` — `EEE MMM d yyyy`, day not zero-padded, local time.
pub fn to_date_string() -> String {
    chrono::Local::now().format("%a %b %-d %Y").to_string()
}

/// TS `Project.resolve`: the nearest ancestor (or self) containing `.git` or
/// `.hg`; the directory itself when no marker is found.
fn workspace_root(directory: &Path) -> PathBuf {
    let start = std::fs::canonicalize(directory).unwrap_or_else(|_| directory.to_path_buf());
    let mut current: &Path = &start;
    loop {
        if current.join(".git").exists() || current.join(".hg").exists() {
            return current.to_path_buf();
        }
        match current.parent() {
            Some(parent) => current = parent,
            None => return start,
        }
    }
}

/// AGENTS.md instructions (plugin `opencode.config.instruction`), rendered as
/// `Instructions from: <path>\n<raw content>`, joined `"\n\n"`.
/// Order: global file first, then project files nearest-first. A missing
/// project file invalidates the whole section (omitted).
fn instructions_text(directory: &Path) -> Option<String> {
    let global_path = paths::config_dir().join("AGENTS.md");
    let mut files: Vec<PathBuf> = Vec::new();
    if global_path.is_file() {
        files.push(global_path.clone());
    }
    let stop = workspace_root(directory);
    let mut current = Some(directory);
    while let Some(dir) = current {
        let file = dir.join("AGENTS.md");
        if file.is_file() && file != global_path && !files.contains(&file) {
            files.push(file);
        }
        if dir == stop {
            break;
        }
        current = dir.parent();
    }
    if files.is_empty() {
        return None;
    }
    let mut rendered: Vec<String> = Vec::new();
    for file in files {
        let content = std::fs::read_to_string(&file).ok()?;
        rendered.push(format!("Instructions from: {}\n{}", file.display(), content));
    }
    Some(rendered.join("\n\n"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn guidance_bullets_follow_tools() {
        let tools = vec!["shell".to_owned(), "write".to_owned(), "edit".to_owned(), "read".to_owned()];
        let p1 = p1_static(&tools);
        assert!(p1.contains("Prefer dedicated tools over shell commands"));
        assert!(p1.contains("Do not chain shell commands"));
        assert!(p1.contains("Use the write tool to create files"));
        assert!(p1.contains("Use the edit tool for targeted changes"));
        // No empty-line run where the placeholder was.
        assert!(!p1.contains("\n\n\n"));
        let none = p1_static(&["read".to_owned()]);
        // No bullets → placeholder becomes empty, leaving an empty line.
        assert!(none.contains("tool calls.\n\n\n# Communication"));
    }

    #[test]
    fn full_prompt_shape() {
        let dir = std::env::temp_dir().join(format!("opencode-sysprompt-{}", opencode_util::uid("t")));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("AGENTS.md"), "# Rules\nBe concise.").unwrap();
        let tools = vec!["shell".to_owned(), "edit".to_owned()];
        let prompt = build(&dir, "opencode", "beam-free", "Beam Free", &tools);
        assert!(prompt.starts_with("You are an AI agent running in OpenCode"));
        assert!(prompt.contains("\n\n# Your Model\n- Name: Beam Free\n- Provider ID: opencode\n- Model ID: beam-free\n"));
        assert!(prompt.contains(&format!("Instructions from: {}\n# Rules\nBe concise.", dir.join("AGENTS.md").display())));
        assert!(prompt.contains("Today's date: "));
        assert!(prompt.contains("<env>\n  Working directory: "));
        assert!(prompt.contains("  Platform: linux\n  Prefer /tmp/opencode over generic system temporary directories such as /tmp; it is pre-created and approved for external access.\n</env>"));
        assert!(prompt.ends_with("make the worktree the session's working directory."));
        // No trailing newline at EOF.
        assert!(!prompt.ends_with('\n'));
        // Date format: `EEE MMM d yyyy`, day not zero-padded.
        let date = to_date_string();
        let day = date.split(' ').nth(2).unwrap();
        assert!(day.len() <= 2 && !day.starts_with('0'));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
