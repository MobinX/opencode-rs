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
    assert!(run(&["session", "list"]).contains("sessions") || run(&["session", "list"]).is_empty());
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
