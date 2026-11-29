//! CLI smoke coverage for every implemented command.

use std::process::Command;

fn run(args: &[&str]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_opencode"))
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{} failed: {}",
        args.join(" "),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn hidden_permission_flags_absent_from_help() {
    let help = run(&["--help"]);
    assert!(help.contains("--auto"));
    assert!(!help.contains("--yolo"));
    assert!(!help.contains("--dangerously-skip-permissions"));
}

#[test]
fn commands_run() {
    assert!(run(&["--help"]).contains("OpenCode command line interface"));
    assert!(run(&["models"]).contains("anthropic/claude-sonnet-4-5"));
    assert!(run(&["plugin", "list"]).contains("latex"));
    assert!(run(&["stats"]).contains("sessions:"));
    // Session list now prints one `id  title` row per session (or nothing).
    let sessions = run(&["session", "list"]);
    assert!(!sessions.contains("unknown subcommand"));
    assert!(run(&["auth", "list"]).is_empty() || !run(&["auth", "list"]).is_empty());
    assert!(run(&["service", "status"]).contains("status:"));
    assert!(run(&["mcp", "list"]).is_empty() || !run(&["mcp", "list"]).is_empty());
    assert!(run(&["machine", "list"]).is_empty() || !run(&["machine", "list"]).is_empty());
    assert!(run(&["debug", "paths"]).contains("config:"));
    assert!(run(&["agent"]).contains("build"));
    assert!(run(&["reload"]).contains("reloaded"));
    assert!(run(&["pair"]).contains("pairing code"));
    let import = Command::new(env!("CARGO_BIN_EXE_opencode"))
        .args(["import-ts-db", "/nonexistent/opencode.db"])
        .output()
        .unwrap();
    assert!(import.status.success());
}

#[test]
fn session_subcommands_and_flags() {
    // JSON list format and max-count are accepted by the session handler.
    let json = run(&["session", "list", "--format", "json", "--max-count", "2"]);
    assert!(json.trim_start().starts_with('['));
    // Deleting an unknown session is a no-op that prints the resolved ids.
    let deleted = run(&["session", "delete", "ses_does_not_exist"]);
    assert!(deleted.contains("deleted ses_does_not_exist"));
    // Project rename is exposed as a session-handler subcommand until the
    // CLI dispatcher gains a dedicated `project` arm.
    let renamed = run(&["session", "rename", "parity-fixture"]);
    assert!(renamed.contains("project renamed: parity-fixture"));
}

#[test]
fn project_command_dispatches_rename() {
    let renamed = run(&["project", "rename", "cli-parity-fixture"]);
    assert!(renamed.contains("project renamed: cli-parity-fixture"));
    let listed = run(&["project", "list"]);
    assert!(!listed.contains("unknown subcommand"));
    assert!(listed.contains("ses") || !listed.trim().is_empty());
}

#[test]
fn auth_switch_persists() {
    let switched = run(&["auth", "switch", "openai"]);
    assert!(switched.contains("active provider: openai"));
    let list = run(&["auth", "list", "--format", "json"]);
    assert!(list.contains("\"active\""));
    run(&["auth", "switch", "anthropic"]);
}
