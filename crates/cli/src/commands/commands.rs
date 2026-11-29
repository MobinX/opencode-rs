//! Port of `packages/cli/src/commands/commands.ts` (`Commands`).

use crate::framework::flag::Flag;
use crate::framework::spec::Spec;

#[allow(non_snake_case)]
pub fn Commands() -> Spec {
    let root_flags = vec![
        Flag::boolean("print-logs", "Print logs to stderr"),
        Flag::boolean("standalone", "Run with a private server instead of the background service"),
        Flag::string("server", "Connect to a server URL instead of the background service"),
        Flag::boolean("auto", "Auto-approve permissions that are not explicitly denied"),
        Flag::boolean("yolo", "").hidden(),
        Flag::boolean("dangerously-skip-permissions", "").hidden(),
        Flag::boolean("continue", "Continue the last session").with_alias("c"),
        Flag::string("session", "Session ID to continue, or to create if it does not exist").with_alias("s"),
        Flag::string("prompt", "Prompt to use"),
        Flag::boolean("mock", "Use the offline mock provider (Rust port)"),
        Flag::string("model", "Model to use (provider/model)").with_alias("m"),
        Flag::string("port", "Port for the Rust HTTP server"),
        Flag::boolean("no-plugins", "Do not load any plugins"),
        Flag::boolean("replay", "Restore session history on resume"),
        Flag::string("replay-limit", "Limit replay to the newest N messages"),
        Flag::boolean("archived", "Create the session archived"),
        Flag::boolean("thinking", "Show thinking blocks"),
    ];

    Spec::make("opencode")
        .describe("OpenCode command line interface")
        .flags(root_flags)
        .commands(vec![
            Spec::make("upgrade")
                .describe("Upgrade OpenCode to the latest or a specific version")
                .alias("update"),
            Spec::make("uninstall")
                .describe("Uninstall OpenCode, keeping session data, configuration, and state")
                .flags(vec![
                    Flag::boolean("dry-run", "Show what would be removed without removing"),
                    Flag::boolean("force", "Skip confirmation prompts").with_alias("f"),
                ]),
            Spec::make("acp")
                .describe("Start an Agent Client Protocol server")
                .flags(vec![Flag::boolean("login", "Run auth login instead of starting the server")]),
            Spec::make("api").describe("Make a request to the running server"),
            Spec::make("auth")
                .describe("Manage authentication")
                .flags(vec![
                    Flag::string("format", "Output format (choices: default, json)"),
                    Flag::string("file", "Credential file to import"),
                ]),
            Spec::make("models")
                .describe("List available models")
                .flags(vec![Flag::boolean("refresh", "Refresh the model catalog before listing")]),
            Spec::make("stats").describe("Show session statistics"),
            Spec::make("mini").describe("Start mini, the interface in the terminal's scrollback"),
            Spec::make("run")
                .describe("Run a prompt non-interactively")
                .flags(vec![
                    Flag::boolean("fork", "Fork the session before continuing"),
                    Flag::string("agent", "Agent to use"),
                    Flag::string("format", "Output format (choices: default, json)"),
                    Flag::repeatable_string("file", "File to attach to the message").with_alias("f"),
                    Flag::string("title", "Session title"),
                    Flag::string("worktree", "Start in a new git worktree, optionally named").with_alias("w"),
                    Flag::boolean("archived", "Create the session archived"),
                    Flag::boolean("thinking", "Show thinking blocks"),
                ]),
            Spec::make("serve")
                .describe("Start the OpenCode server")
                .flags(vec![
                    Flag::string("hostname", ""),
                    Flag::string("port", ""),
                    Flag::repeatable_string("cors", "Additional allowed CORS origin (repeat for multiple origins)"),
                    Flag::boolean("service", ""),
                    Flag::boolean("stdio", ""),
                ]),
            Spec::make("debug").describe("Debug commands"),
            Spec::make("mcp")
                .describe("Manage MCP servers")
                .flags(vec![
                    Flag::string("url", "URL for a remote MCP server"),
                    Flag::boolean("global", "Write to the global config"),
                    Flag::repeatable_string("header", "Header for a remote MCP server"),
                    Flag::repeatable_string("env", "Environment variable for a local MCP server"),
                ]),
            Spec::make("plugin").describe("Manage plugins"),
            Spec::make("session")
                .describe("Manage sessions")
                // `project` is dispatched to the project handler, which shares
                // the session flags (`--server`, `--format`, ...).
                .alias("project")
                .flags(vec![
                    Flag::string("max-count", "Limit to N most recent sessions").with_alias("n"),
                    Flag::string("format", "Output format (choices: table, json)"),
                    Flag::boolean("sanitize", "Redact sensitive data when exporting"),
                    Flag::string("file", "File to import"),
                    Flag::string("directory", "Directory in which to import the session"),
                ]),
            Spec::make("service").describe("Manage the background service"),
            Spec::make("agent").describe("Manage agents"),
            Spec::make("machine").describe("Manage machines"),
            Spec::make("pair").describe("Pair with a remote server"),
            Spec::make("reload").describe("Reload configuration"),
            Spec::make("import-ts-db").describe("Import sessions from a TypeScript opencode database"),
            Spec::make("help").describe("Show help"),
        ])
}
