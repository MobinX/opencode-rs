# opencode — Rust port (fresh workspace, option B)

A from-scratch Rust implementation of the terminal-first parts of
[OpenCode](https://github.com/anomalyco/opencode) (v2.4.1, TypeScript + Bun). It mirrors the
TypeScript package hierarchy and keeps type/function/file names where Rust allows it. There is
**no Node/Bun runtime, no JavaScript host and no Luau VM**: providers, tools and plugins are all
Rust.

See `PLAN.md` for the analysis and `STATUS.md` for what is implemented.

## opencode.ai free models

Free-tier models (`opencode/beam-free`, `opencode/hy4-flash-free`, `opencode/big-pickle`,
and every other `opencode/*-free` model) work out of the box — no API key. The Rust client
impersonates the real Bun-based TS opencode at the TLS layer (BoringSSL, Bun's ClientHello)
and on the wire (exact headers, TS-shaped system prompt with the `<env>` block). The full
implementation contract — TLS fingerprint settings, headers, body rules, session
registration, verification steps — is documented in
[AGENTS.md](AGENTS.md) ("Free-model access contract").

> **Warning:** `crates/fetch/`, `crates/ai/src/provider/openai.rs`, and
> `crates/core/src/session/context.rs` are load-bearing for free-model access. Changing
> them breaks every free model with `HTTP 429`. See AGENTS.md before touching them.

## Download

Every push to `main` builds release binaries for Linux **x86-64**, **arm64** and
**arm (32-bit)** and publishes them to the versioned GitHub release (tag `v0.1.0`,
always pointing at the newest build):

```sh
# x86-64
curl -LO https://github.com/MobinX/opencode-rs/releases/latest/download/opencode-x86_64-unknown-linux-gnu.tar.gz
tar xzf opencode-x86_64-unknown-linux-gnu.tar.gz
```

Workflow: [.github/workflows/release.yml](.github/workflows/release.yml).

## Build and run

```sh
cargo build --release
./target/release/opencode --help
./target/release/opencode models
./target/release/opencode plugin list
./target/release/opencode --mock run "hello from rust"
./target/release/opencode serve --port 4096 --mock
```

`--mock` uses the offline provider, so the vertical slice runs without any API key. With a real
key set (`ANTHROPIC_API_KEY` or `OPENAI_API_KEY`) the corresponding provider streams real SSE
responses. `OPENAI_BASE_URL` / `ANTHROPIC_BASE_URL` override the endpoints.

## Directory mapping

| TypeScript source | Rust crate |
|---|---|
| `packages/util/src/**` | `crates/util/src/**` |
| `packages/protocol/src/**` | `crates/protocol/src/**` |
| `packages/cli/src/config/**` | `crates/config/src/**` |
| `packages/ai/src/**` | `crates/ai/src/**` |
| `packages/core/src/session/**`, `tool/**` | `crates/core/src/session/**`, `tool/**` |
| `packages/plugin/src/**` | `crates/plugin-abi/src/**`, `crates/plugin/src/**` |
| `packages/server/src/**` | `crates/server/src/**` |
| `packages/tui/src/**` | `crates/tui/src/**` |
| `packages/cli/src/**` | `crates/cli/src/**` |

Rule: `<file>.ts` → `<file>.rs`, `index.ts` → `mod.rs`. `class Foo` → `struct Foo` + `impl Foo`.
Names that are not snake_case keep their TS spelling with `#[allow(non_snake_case)]`.

## HTTP API

The in-process server listens on `127.0.0.1` and implements 40+ routes across all 42 handler
groups: status/config/project, session + message CRUD, agent/command/skill/mcp/plugin/provider/
model, credential/permission/flag/migration/usage/vcs/worktree/location/machine, file/shell,
artifact/automation/blob/debug/form/generate/integration/job/media/push/reference/rpc/space/
voice/websearch, pty/persistent-pty and `/api/event` (SSE).

Sessions, messages and typed entities persist to SQLite at `$XDG_DATA_HOME/opencode/opencode.db`.
`/api/event` is a streaming SSE feed (first frame `server.connected`); `/api/pty/socket` is a
WebSocket bridge to a real PTY. OAuth device-code flows are available at
`/api/oauth/{authorize,poll,remote/*,refresh}`, with memory/keychain/env credential backends.
The session engine includes compaction, instruction discovery, history/revert and subagents.
Phase 2 adds 26 Rust tools, 9 streaming providers with retry/cache, a native `cdylib` plugin ABI,
a Rust MCP client/server and the `opencode acp` agent — no Node, Bun or Luau runtime.
Phase 3 replaces the line REPL with a full-screen native TUI (`crates/ui` + `crates/tui`):
themes, keymap, dialogs, session/model pickers, diff review, mini scrollback, mouse/resize,
OSC 8 links and OSC 52 clipboard. Syntax highlighting uses tree-sitter grammars with upstream
highlight queries. Phase 4 completes the CLI command surface, adds an installer/packaging/CI and
records accepted deviations in `parity/DEVIATIONS.md` and classifies all 136 upstream deviations
in `parity/DEVIATIONS-136.md`. Tool calls are gated by an interactive permission channel, and
Bedrock supports streaming AWS event-stream responses.

## Tests

```sh
cargo test --workspace
```

## Importing TypeScript sessions

`opencode import-ts-db [path]` reads a TypeScript `opencode.db` read-only and imports
`session_v2`, `session_message` and `session_part` rows into the Rust database. Path defaults to
the TS channel database under `$XDG_DATA_HOME/opencode` (`opencode.db`). Import is one-way: the
TS database is never modified.


## OpenCode free models

The Rust client supports the hosted free models used by opencode:

```sh
opencode --model opencode/beam-free run "Say OK"
```

Provider `opencode` uses `https://opencode.ai/inference/openai/v1` with the public key. Available
free model IDs include `beam-free`, `hy4-flash-free`, `seaglass-alpha-free`,
`tidepool-alpha-free`, `iceman-free`, `flint-40b-free`, `deepseek-v4.1-flash-free`,
`nemotron-3.5-super-vl-free`, `mimo-v2.6-flash-free` and `nemotron-3.5-lightning-free`.
Free usage is quota-limited; when the quota is exhausted the API returns HTTP 429. Set
`OPENCODE_NO_FALLBACK=1` to surface that error instead of falling back to the offline mock provider.
