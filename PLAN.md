# Rust port of OpenCode — analysis + 2-hour execution plan

## 1. What I actually found

There are **two different repos** called opencode:

| Repo | Language | Status |
|---|---|---|
| `github.com/opencode-ai/opencode` | Go | Archived, moved to `charmbracelet/crush` |
| `github.com/anomalyco/opencode` (formerly `sst/opencode`) | TypeScript (Bun) | The one you mean, v2.4.1 |

I cloned the TypeScript one to `/tmp/opencode-ts` (318 MB, ~14,400 files).

### Size of the TypeScript source

Measured `.ts`/`.tsx` lines of code (excluding generated assets):

| Package | Files | LOC | Role |
|---|---:|---:|---|
| `packages/app` | 1,302 | 375,015 | web/desktop app UI |
| `packages/core` | 1,026 | 259,480 | session engine, tools, providers, MCP, DB, plugins |
| `packages/gui-plugins` | 1,268 | 153,547 | GUI plugin ecosystem |
| `packages/tui` | 544 | 121,910 | terminal UI (opentui + SolidJS) |
| `packages/ai` | 505 | 96,932 | provider/model layer |
| `packages/ui` | 344 | 72,698 | shared UI |
| `packages/session-ui` | 302 | 62,475 | session UI |
| `packages/cli-rs` | 613 | 34,857 | **already a Rust port** (+ parity fixtures) |
| `packages/cli` | 218 | 28,659 | CLI entry |
| `packages/server` | 135 | 18,951 | Hono HTTP server + ~50 handlers |
| `packages/plugin` | 94 | 11,999 | plugin runtime |
| all others | ~1,000 | ~90,000 | protocol, sdk, schema, data, etc. |
| **Total** | **~6,400 TS files** | **~1.43 M LOC** | |

Key dependencies: Effect 4, Hono, Zod 4, SolidJS 1.9, `@opentui/*` 0.9.9, drizzle + SQLite, Bun runtime.

### The big discovery: a Rust port already exists

`packages/cli-rs/` is a **693-file, ~299k-LOC Rust workspace** (17 crates, edition 2024):

```
crates/tui        106,285 LOC     crates/plugin      38,933 LOC
crates/api-types   19,234 LOC     crates/cli         18,149 LOC
crates/mini        17,497 LOC     crates/ui          17,169 LOC
crates/store       15,605 LOC     crates/mermaid     14,734 LOC
crates/acp         12,705 LOC     crates/plugin-abi  11,090 LOC
crates/local        7,556 LOC     crates/api          4,899 LOC
crates/service      4,785 LOC     crates/util         4,708 LOC
crates/latex        3,002 LOC     crates/drive        1,315 LOC
crates/parity       1,030 LOC     + 136 documented parity deviations
```

It has Rust crates for the API client, TUI, plugin host, plugin ABI/SDK, local storage, ACP, and even Rust built-in plugins (latex, mermaid). Docs: `docs/architecture.md`, `docs/plugin-abi.md`, `docs/plugins.md`, `docs/testing.md`.

**But it is a client, not a full rewrite.** It starts the *TypeScript* server (`opencode serve`) and talks to it over HTTP; it still runs TypeScript TUI plugins on Bun, plus Luau plugins. The session engine, tools, providers, MCP, database, and HTTP server remain TypeScript (`packages/core`, `packages/server`, `packages/ai`).

Cargo/rustup are **not installed** in this environment yet.

## 2. Feasibility verdict (important)

A "first-to-last, full, 1:1, name-preserving port" of ~1.43 M TS LOC cannot be done in 2 hours by any agent. Even mechanical translation at ~5,000 LOC/hour would take ~290 hours; realistic full parity (Effect runtime, opentui replacement, SQLite + drizzle schema, provider streaming, MCP, plugin ecosystem, web app) is a multi-week team effort.

Also, two requirements conflict and must be relaxed slightly:
- TypeScript has **classes**; Rust has `struct` + `impl`. Same name, different construct.
- TypeScript uses `camelCase`; Rust uses `snake_case`. Exact names are possible with `#[allow(non_snake_case)]`, but that hurts idiomatic Rust.
- Effect's typed errors/dependencies map to `Result<T, E>` + `async fn`, not a 1:1 construct.

**What 2 hours can realistically deliver:** a compiling Rust workspace that mirrors the TS directory hierarchy and naming, with a **working vertical slice** — CLI parse → config → protocol types → API client → one session/tool loop → provider streaming → native Rust plugin ABI → minimal TUI — built on top of the existing `cli-rs` code so we do not retype 299k LOC.

## 3. The 2-hour plan (clock starts now)

Strategy: **extend `packages/cli-rs`, do not start from zero.** Port the TS server slice behind the same protocol so the Rust binary stops needing `opencode serve`.

### 0:00–0:10 — Setup / baseline
1. Install toolchain: `curl https://sh.rustup.rs -sSf | sh -s -- -y` (needs ~2–3 min), then `rustc --version`.
2. Copy `packages/cli-rs` into `/home/ubuntu/opencode-rs/` as the starting workspace; keep `/tmp/opencode-ts` as the read-only reference.
3. Freeze the baseline: record `cargo test` count and note all 136 known parity deviations.

### 0:10–0:25 — Mirror the directory hierarchy (the "same structure" requirement)
Create one crate per TS package, keeping folder/file names, translating `.ts` → `.rs`:

```
crates/
  cli/          <- packages/cli/src/**        (args.rs, commands/*, parse.rs)
  core/         <- packages/core/src/**       (session/, tool/, config/, plugin/, mcp/)
  server/       <- packages/server/src/**     (handlers/*.rs, api.rs, auth.rs)
  ai/           <- packages/ai/src/**         (provider/, model/)
  protocol/     <- packages/protocol/src/**   (generated schema -> types.rs)
  plugin/       <- packages/plugin/src/**
  tui/          <- already exists in cli-rs
  plugin-abi/   <- already exists in cli-rs
  ...
```
Rule: `packages/<pkg>/src/<dir>/<file>.ts` → `crates/<pkg>/src/<dir>/<file>.rs`; TS barrel `index.ts` → `mod.rs`; tests stay in `#[cfg(test)]` modules in the same file.

### 0:25–0:50 — Protocol + client + CLI (names 1:1)
- `protocol`: port Zod schemas to `serde` derive structs/enums; keep field names exactly (use `#[serde(rename_all = "camelCase")]` where needed).
- `api-types`: reuse generated `types.rs` / `client.rs` from cli-rs.
- `cli`: reuse the existing command table, parser, help/completion output from cli-rs; add `--server` removal path that uses the new in-process Rust server.
- Definition of done: `opencode --help` matches TS byte-for-byte (parity test already exists).

### 0:50–1:20 — Core slice: config → session → tools → provider
Port only the hot path, keeping function names:
- `core/config`: JSONC config loader (reuse `crates/local/src/jsonc.rs`).
- `core/session`: `Session`, `Message`, `Part`, `run()`, the message loop from `packages/core/src/session/*`.
- `core/tool`: `Tool` trait + `Registry`; port exactly three tools first: `bash`, `read`, `write` (`src/tool/bash.ts` → `crates/core/src/tool/bash.rs`).
- `ai/provider`: one streaming adapter with the same method names (`stream`, `complete`) for Anthropic + OpenAI-compatible APIs; `reqwest` already wired in `crates/api`.
- `server`: Hono handlers → axum/tiny HTTP handlers (`handlers/session.rs`, `handlers/message.rs`, `handlers/config.rs`).

### 1:20–1:40 — All plugins in Rust (your explicit requirement)
- Keep `plugin-abi` as the single contract; port SDK types from `packages/plugin/src/**` with identical exported names.
- Replace the Bun-hosted TS carrier and the Luau carrier with a **native Rust carrier only**: plugin discovery + `cdylib` ABI loading via `plugin-abi` (see `docs/plugin-abi.md`), plus the already-Rust `latex` and `mermaid` plugins.
- Delete/disable `ts` and `luau` features from Cargo features so no JS runtime is needed.

### 1:40–1:55 — TUI + wiring
- Reuse `crates/tui` (106k LOC) and `crates/ui` from cli-rs; point the client at the in-process Rust server instead of `opencode serve`.
- If the TUI build is too slow (~10 min cold), wire a headless REPL fallback so a smoke test still passes. OpenTUI's native library must be installed via `bun run --cwd packages/cli-rs cargo ...` (per cli-rs README).

### 1:55–2:00 — Verify + hand off
- `cargo build --release --bin opencode-native`, `cargo test -p opencode-cli`, run one prompt end-to-end with a real provider key.
- Write `STATUS.md`: what is ported, what is stubbed, and the ordered backlog.

## 4. TS → Rust conversion rules (apply file by file)

| TypeScript | Rust |
|---|---|
| `export class Foo` | `pub struct Foo` + `impl Foo` |
| `export interface Foo` / `type Foo = {...}` | `pub struct Foo { ... }` / `pub enum Foo` |
| `type A = B \| C` (union) | `pub enum A { B(B), C(C) }` |
| `namespace Foo` / file | `pub mod foo;` (`mod.rs` for `index.ts`) |
| `async fn f(): Promise<T>` | `pub async fn f() -> Result<T, Error>` |
| `Effect<E, T>` | `Result<T, E>` / `anyhow::Result` + `async` |
| Zod schema | `#[derive(Serialize, Deserialize)]` struct + validation fn |
| `Record<string, T>` | `HashMap<String, T>` / `IndexMap` |
| `import x from "./y"` | `use crate::y::x;` |
| `export const X = ...` | `pub static X: ...` / `pub fn X()` (`#[allow(non_snake_case)]` if exact name required) |
| class private field | private struct field + methods |
| callbacks/EventEmitter | `tokio::sync::mpsc` / trait object `dyn Fn` |
| `node-pty` | `tokio::process::Command` + PTY crate |
| drizzle + sqlite | `rusqlite` / `sqlx` with the same migration SQL |

Name preservation: keep file, module, type, function, and variable names identical where legal; use `#[allow(non_snake_case)]` on items whose TS name must be preserved exactly. Document every intentional difference in `parity/deviations/` like cli-rs already does.

## 5. Honest "full port" backlog (after the 2-hour slice)

1. Rust server: all ~50 Hono handlers, auth, event stream, WebSocket/PTY sockets.
2. Core: all tools, permissions, MCP, worktree, persistent PTY, scheduler/jobs, KV, credentials, OAuth.
3. Providers: full `packages/ai` catalog with streaming, tool calling, reasoning, caching.
4. Database: drizzle migrations → Rust SQL layer, session storage parity.
5. Plugin ecosystem: port all bundled plugins to native Rust ABI; ship Rust SDK + docs.
6. UI: web app (`app`) and desktop shell are out of scope for a terminal-first Rust rewrite; decide whether to keep them as external web assets or port separately.
7. Parity suite: keep the 136 documented deviations and drive them to zero.

With LLM assistance, a realistic estimate for full parity is **3–6 weeks of focused work**, not 2 hours. The 2-hour window is best spent proving the vertical slice end-to-end and leaving a precise backlog.

## 6. Decision needed before execution

- **A (recommended):** extend existing `packages/cli-rs` — fastest, keeps 299k LOC and 136 parity tests.
- **B:** fresh standalone Rust workspace that mirrors the TS tree from scratch — cleaner "1:1" but throws away the existing port.

I recommend A. Say "go A" (or "go B") and I will start at phase 0.
