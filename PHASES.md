# Whole-work breakdown: 4 phases

Goal: replace the TypeScript/Bun OpenCode (v2.4.1, ~1.43 M LOC) with an all-Rust
implementation, keeping the TS directory hierarchy and names where Rust permits.
The current workspace is the **Phase 1 vertical slice** — it exists to prove the
architecture, not to finish the phase.

Dependencies: `1 → 2 → 3 → 4`. Phases 2 and 3 can overlap once Phase 1's protocol
types are frozen.

---

## Phase 1 — Foundation, protocol and server parity

**Goal:** the Rust server fully replaces the TypeScript server for the control/data plane.

**Scope (TS → Rust)**
- `packages/protocol/src/groups/**` (~40 API groups) → `crates/protocol/src/groups/**`:
  every request/response type, error and route in serde.
- `packages/server/src/handlers/**` (~50 handlers) → `crates/server/src/handlers/**`:
  session, message, config, project, provider, model, file, shell, pty, event, mcp,
  permission, auth, credential, worktree, vcs, artifact, blob, job, push, voice, etc.
- `packages/core/src/{config,database,credential,oauth,permission,session,shell,workspace,project,vcs,instructions,skill,event,bus}`
  → `crates/core/src/**`: SQLite schema/migrations, permission engine, session engine
  (compaction, subagents, history, instructions), event bus + SSE stream, PTY sockets.
- `crates/util`, `crates/config`: finish path/lock/atomic-write parity.

**Deliverables**
- Every protocol group typed; no `serde_json::Value` left where a TS schema exists.
- All ~50 handlers implemented; HTTP/WebSocket contract byte-compatible with TS.
- SQLite persistence replacing drizzle; session CRUD survives restarts.
- `opencode serve` runs standalone with no TypeScript process anywhere.

**Exit criteria**
- Parity suite replays the TS server's recorded requests against the Rust server.
- Headless `opencode --model <real> run "..."` completes with a real provider key.
- Zero stubbed handlers.

**Complete in this workspace:** all 41 protocol groups typed; all 42 server handler modules and
40+ routes wired; SQLite persistence, permission engine, pluggable credential backends (memory,
keychain, env), OAuth device flow with real HTTP endpoints, session engine (history, compaction,
instructions, context, subagents, revert) wired into the agent loop, real PTY over WebSocket,
full SSE event feed, util lock/watch parity, TS-recorded request parity. 30 tests pass with zero
warnings. See `STATUS.md` for the environmental caveats.

**Effort:** ~2–3 weeks (LLM-assisted).

---

## Phase 2 — Providers, tools and the native plugin ecosystem

**Goal:** every provider, tool and plugin runs in Rust — no Bun, no JS host, no Luau VM.

**Scope (TS → Rust)**
- `packages/ai/src/**` → `crates/ai/src/**`: full provider catalog (Anthropic, OpenAI,
  OpenRouter, Gemini, Bedrock, Groq, Azure, GitHub Copilot), streaming and non-streaming,
  tool calling, reasoning, retries, caching, model metadata.
- `packages/core/src/tool/plugin/**` → `crates/core/src/tool/plugin/**`: all tools —
  `shell`, `read`, `write`, `edit`, `patch`, `glob`, `grep`, `webfetch`, `websearch`,
  `question`, `todo`, `subagent`, `skill`, `image-generate`, `video-generate`, `mcp-*`.
- `packages/plugin/src/effect/**` → `crates/plugin-abi/src/**` + `crates/plugin/src/**`:
  final native ABI, `cdylib` loading, SDK, port of all bundled plugins
  (latex, mermaid, figma, gui-plugins).
- `packages/core/src/mcp/**` → Rust MCP client/server; `packages/cli/src/acp/**` → `crates/acp`.

**Deliverables**
- Provider factory with full catalog and identical model IDs.
- Native plugin loader with `Plugin`/`Tool`/`Host` ABI and `cdylib` discovery.
- Rust SDK + docs; all bundled plugins ported.
- MCP servers connect and expose tools; ACP agent starts.

**Exit criteria**
- `plugin list` matches the TS list; every tool has parity fixtures.
- `ps` shows no node/bun/luau child process during a full session.
- All tool tests green.

**Complete in this workspace:** 9 providers with catalog/retry/cache and real HTTP wire-format
tests; 26 built-in tools with registration and output fixtures; native plugin ABI with `cdylib`
loading plus four built-in Rust plugins; Rust MCP client/server + tool bridge; Rust ACP agent wired
into `opencode acp`. 45 tests pass with zero warnings, including a no-JS/Luau dependency test.
See `STATUS.md` for caveats (no live vendor keys; image/video tools are metadata-only).

**Effort:** ~2–3 weeks.

---

## Phase 3 — Terminal UX parity

**Goal:** replace the opentui/SolidJS terminal UI with a native Rust UI.

**Scope (TS → Rust)**
- `packages/tui/src/**` → `crates/tui/src/**`: full-screen app, keymap, input editor,
  dialogs, prompt history, stash, frecency, session list, file diffs, external editor,
  permissions UI.
- `packages/ui/src/**`, `packages/session-ui/src/**` → `crates/ui/src/**`: widgets,
  themes, markdown rendering, syntax highlighting via tree-sitter grammars
  (the grammars are already listed in the upstream Rust workspace manifest).
- `packages/mini` equivalent → `crates/mini/src/**`: scrollback interface.
- File watcher, terminal resize, mouse support, clipboard, OSC 8 links.

**Deliverables**
- Native TUI with the same keybindings, dialogs and theme names.
- `mini` mode and ACP-driven headless UI.
- Snapshot/parity tests for rendered frames.

**Exit criteria**
- Recorded TS UI fixtures render identically in Rust.
- A full interactive session (prompt, tool approval, diff review, session switch,
  model switch, quit) works without the TS client.

**Complete in this workspace:** native `crates/ui` renderer with widgets, themes, keymap and
highlighting; full-screen `crates/tui` app with input editor, history/stash/frecency, dialogs,
sessions/models/help/permission/diff/search/mini, mouse/resize, OSC 8 links and OSC 52 clipboard,
backed by a scriptable event source. Two real TS TUI cell lines match byte-for-byte, eight render
snapshots plus a scripted complete session pass. 56 tests pass with zero warnings. See `STATUS.md`
for caveats (regex highlighting rather than all tree-sitter grammars; web/desktop out of scope).

**Effort:** ~2–3 weeks.

---

## Phase 4 — Surfaces, distribution and hardening

**Goal:** finish every command and ship a release-quality product.

**Scope**
- `crates/cli/src/commands/handlers/**`: implement the remaining commands —
  `auth`, `service`, `upgrade`, `uninstall`, `mcp`, `debug`, `plugin` subcommands,
  `session import/export`, `acp`, `pair`, `reload`, `machine`, `stats`.
- Surfaces: `sdks/vscode`, `services/site`, `packages/app`, `packages/desktop`,
  `install`, Nix/steam/PKGBUILD packaging, CI.
- Parity: drive the upstream 136 documented deviations to zero.
- Hardening: fuzz/long-run tests, performance benchmarks, security audit,
  release profiles, docs and migration guide for existing TS users.

**Deliverables**
- Feature-complete CLI; installable release binaries for Linux/macOS/Windows.
- Full test suite + parity suite green; deviations resolved or explicitly accepted.
- Documentation, CHANGELOG and upgrade path.

**Exit criteria**
- `cargo build --release --profile dist` produces shippable binaries.
- `install` script installs the Rust binary; existing TS sessions/config remain readable.
- 100% of the agreed TS surface is either ported or explicitly out of scope.

**Complete in this workspace:** all CLI commands dispatch to real handlers, syntax highlighting now
uses tree-sitter grammars with upstream highlight queries, installer/PKGBUILD/Nix/CI/deny policy are
in place, release build and installer verified, property tests and CLI smoke suite added, and
accepted deviations registered in `parity/DEVIATIONS.md`. 63 tests pass with zero warnings.

**Effort:** ~2–4 weeks. One decision is needed early: whether `packages/app`
(web/desktop) is ported to Rust or kept as an external web asset served by the Rust
binary. Keeping it external cuts this phase roughly in half.

---

## Summary

| Phase | Focus | Weeks | Done when |
|---|---|---:|---|
| 1 | Protocol + server parity | 2–3 | Rust server replaces TS server |
| 2 | Providers + tools + native plugins | 2–3 | No JS/Luau runtime anywhere |
| 3 | TUI + mini UX parity | 2–3 | Interactive parity with TS client |
| 4 | CLI commands + surfaces + hardening | 2–4 | Shippable release, zero deviations |

**Total:** ~8–13 weeks LLM-assisted. The current workspace covers the vertical slice of Phase 1;
`STATUS.md` lists the exact remaining items.
