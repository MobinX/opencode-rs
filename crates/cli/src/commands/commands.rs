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
    ];

    Spec::make("opencode")
        .describe("OpenCode command line interface")
        .flags(root_flags)
        .commands(vec![
            Spec::make("upgrade")
                .describe("Upgrade OpenCode to the latest or a specific version")
                .alias("update"),
            Spec::make("uninstall").describe("Uninstall OpenCode, keeping session data, configuration, and state"),
            Spec::make("acp").describe("Start an Agent Client Protocol server"),
            Spec::make("api").describe("Make a request to the running server"),
            Spec::make("auth").describe("Manage authentication"),
            Spec::make("models").describe("List available models"),
            Spec::make("stats").describe("Show session statistics"),
            Spec::make("mini").describe("Start mini, the interface in the terminal's scrollback"),
            Spec::make("run")
                .describe("Run a prompt non-interactively")
                .flags(vec![
                    Flag::boolean("fork", "Fork the session before continuing"),
                    Flag::string("agent", "Agent to use"),
                    Flag::string("format", "Output format (choices: default, json)"),
                    Flag::repeatable_string("file", "File to attach to the message"),
                    Flag::string("title", "Session title"),
                ]),
            Spec::make("serve")
                .describe("Start the OpenCode server")
                .flags(vec![
                    Flag::string("hostname", ""),
                    Flag::string("port", ""),
                    Flag::repeatable_string("cors", "Additional allowed CORS origin (repeat for multiple origins)"),
                    // Started by the service manager: registers service.json for
                    // client discovery (same as a plain `serve` here).
                    Flag::boolean("service", ""),
                    // Accepted for TS parity; the Rust server does not implement
                    // a stdio transport yet.
                    Flag::boolean("stdio", ""),
                ]),
            Spec::make("debug").describe("Debug commands"),
            Spec::make("mcp").describe("Manage MCP servers"),
            Spec::make("plugin").describe("Manage plugins"),
            Spec::make("session").describe("Manage sessions"),
            Spec::make("service").describe("Manage the background service"),
            Spec::make("agent").describe("Manage agents"),
            Spec::make("machine").describe("Manage machines"),
            Spec::make("pair").describe("Pair with a remote server"),
            Spec::make("reload").describe("Reload configuration"),
            Spec::make("import-ts-db").describe("Import sessions from a TypeScript opencode database"),
            Spec::make("help").describe("Show help"),
        ])
}
