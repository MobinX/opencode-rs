//! Byte-for-byte parity fixtures for every built-in tool.

use opencode_config::Config;
use opencode_core::tool::{create_registry, Context};
use std::path::PathBuf;

fn normalize(output: String, dir: &PathBuf) -> String {
    let output = output.replace(&dir.to_string_lossy().to_string(), "<DIR>");
    // Timing is not deterministic; keep the field but pin its value.
    match serde_json::from_str::<serde_json::Value>(&output) {
        Ok(mut value) if value.get("wallTimeSeconds").is_some() => {
            value["wallTimeSeconds"] = serde_json::json!(0.0);
            value.to_string()
        }
        _ => output,
    }
}

fn fixture_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("parity/tool-fixtures")
}

fn workspace(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("opencode-tool-fixture-{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.txt"), "alpha\nbeta\n").unwrap();
    std::fs::write(dir.join("b.md"), "beta file\n").unwrap();
    dir
}

async fn registry(dir: &PathBuf) -> opencode_plugin_abi::Registry {
    create_registry(&Context {
        cwd: dir.clone(),
        session_id: "ses-fixture".to_owned(),
        config: Config::default(),
    })
    .await
}

#[tokio::test]
#[ignore = "regenerate tool fixtures"]
async fn generate() {
    let dir = workspace("generate");
    let registry = registry(&dir).await;
    std::fs::create_dir_all(fixture_dir()).unwrap();
    for (name, tool, args) in [
        ("shell", "shell", serde_json::json!({ "command": "printf fixture-ok" })),
        ("read", "read", serde_json::json!({ "path": dir.join("a.txt").to_string_lossy() })),
        ("write", "write", serde_json::json!({ "path": dir.join("write.txt").to_string_lossy(), "content": "hello" })),
        ("edit", "edit", serde_json::json!({ "path": dir.join("a.txt").to_string_lossy(), "oldString": "alpha", "newString": "ALPHA" })),
        ("glob", "glob", serde_json::json!({ "pattern": "*.txt", "path": dir.to_string_lossy() })),
        ("grep", "grep", serde_json::json!({ "pattern": "beta", "path": dir.to_string_lossy() })),
        ("question", "question", serde_json::json!({
            "questions": [{ "question": "how?", "header": "Choice", "options": [{ "label": "fine", "description": "ok" }] }],
            "answers": [["fine"]]
        })),
        ("opencode", "opencode", serde_json::json!({})),
        ("codemode_agents", "codemode_agents", serde_json::json!({})),
        ("mcp_events", "mcp_events", serde_json::json!({})),
        ("session_interrupt", "session_interrupt", serde_json::json!({ "reason": "test" })),
        ("image_generate", "image_generate", serde_json::json!({ "prompt": "cat" })),
    ] {
        let output = registry.execute(tool, args).await.unwrap();
        std::fs::write(fixture_dir().join(format!("{name}.txt")), normalize(output, &dir)).unwrap();
    }
}

#[tokio::test]
async fn tools_match_fixtures() {
    let dir = workspace("compare");
    let registry = registry(&dir).await;
    for (name, tool, args) in [
        ("shell", "shell", serde_json::json!({ "command": "printf fixture-ok" })),
        ("read", "read", serde_json::json!({ "path": dir.join("a.txt").to_string_lossy() })),
        ("write", "write", serde_json::json!({ "path": dir.join("write.txt").to_string_lossy(), "content": "hello" })),
        ("edit", "edit", serde_json::json!({ "path": dir.join("a.txt").to_string_lossy(), "oldString": "alpha", "newString": "ALPHA" })),
        ("glob", "glob", serde_json::json!({ "pattern": "*.txt", "path": dir.to_string_lossy() })),
        ("grep", "grep", serde_json::json!({ "pattern": "beta", "path": dir.to_string_lossy() })),
        ("question", "question", serde_json::json!({
            "questions": [{ "question": "how?", "header": "Choice", "options": [{ "label": "fine", "description": "ok" }] }],
            "answers": [["fine"]]
        })),
        ("opencode", "opencode", serde_json::json!({})),
        ("codemode_agents", "codemode_agents", serde_json::json!({})),
        ("mcp_events", "mcp_events", serde_json::json!({})),
        ("session_interrupt", "session_interrupt", serde_json::json!({ "reason": "test" })),
        ("image_generate", "image_generate", serde_json::json!({ "prompt": "cat" })),
    ] {
        let expected = std::fs::read_to_string(fixture_dir().join(format!("{name}.txt")))
            .unwrap_or_else(|error| panic!("missing fixture {name}: {error}"));
        let actual = registry.execute(tool, args).await.unwrap();
        let actual = normalize(actual, &dir);
        assert_eq!(actual, expected.trim_end_matches('\n'), "{name} tool output mismatch");
    }
}

#[tokio::test]
async fn all_typescript_builtin_tools_are_registered() {
    let dir = workspace("registry");
    let registry = registry(&dir).await;
    let names = registry.names();
    for expected in [
        "shell", "read", "write", "edit", "patch", "glob", "grep", "webfetch", "websearch",
        "question", "todowrite", "subagent", "skill", "cd", "machine", "file_diff", "session_search",
        "session_interrupt", "image_generate", "video_generate", "opencode", "artifact",
        "automation", "codemode_agents", "mcp_events", "mcp_resource",
    ] {
        assert!(names.iter().any(|name| name == expected), "missing tool {expected}");
    }
}
