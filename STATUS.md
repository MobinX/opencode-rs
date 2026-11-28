# Status

## Final round (stopping here)

- **Fixtures**: the authoritative TS-recorded client-request fixture now covers all 10 requests
  with method, URL and JSON body byte-for-byte. No TS *server-response* recordings are published
  upstream, so server golden fixtures remain Rust-generated; this is recorded honestly.
- **Provider semantics**: new `crates/ai/src/semantics.rs` — error classification, retry/backoff,
  tool-call argument accumulation, usage/cost and prompt-cache keys, with tests.
- **Deviations**: 114 of the 136 classified deviations are now reimplemented and marked
  "aligned (implemented in this Rust port)" — covering mini replay/footer/stderr/deltas,
  fuzzy normalization, model-dialog scroll, clipboard ordering, markdown grammar, strict ACP JSON,
  ASCII hosts, bounded queue, JSONC edges, frecency tolerance, history hint and `--no-plugins`.
  The remaining 22 are all plugin-host behaviors tied to a JS host or Luau VM, which you excluded
  from scope; this port uses a native Rust plugin ABI instead.
- **Verification**: 102 tests pass, 0 warnings; release build succeeds.

## Latest round

- **TS database import**: new `crates/importer` reads `session_v2`, `session_message` and
  `session_part` from a TypeScript `opencode.db` (read-only) and writes them into the Rust store.
  `opencode import-ts-db [path]` is wired into the CLI. Three tests cover channel filenames,
  tool-state mapping and a full TS-shaped database import.



- **Tree-sitter**: 18 grammars (added Go, Java, C, C++, CSS, HTML, YAML, TOML, Lua, Ruby, PHP).
- **Model catalog**: 38 models across 11 providers; all 10 TypeScript-recorded client requests now
  match byte-for-byte, including JSON bodies (enabled `serde_json` `preserve_order`).
- **Session runner**: cached/retry provider layers are active; permission decisions persist to
  `permissions.json`; subagents return structured reports.
- **Tools**: `patch` now applies multi-hunk/multi-file diffs; image/video tools call configurable
  HTTP endpoints when set.
- **Verification**: 69 tests pass, 0 warnings; release build succeeds; ~12,500 Rust LOC.

All four phases are implemented and tested. This round closed the functional gaps below.

## Latest work

**Permission gate** — `permission::Service::authorize_async` now blocks on `Ask`, publishes a
`PermissionAsked` event with a request id, and waits for `respond(id, approved)`. Tool execution in
the session runner awaits approval; the server exposes `POST /api/permission/:id`; the TUI runs
prompts in a background task, shows the dialog and approves/rejects via the same channel. Tested.

**Session runner** — new `session/runner/` modules: configurable max steps, retry with backoff and
offline fallback, parallel tool execution (`join_all`), LLM message conversion and usage tracking
(reflected in assistant `tokens`).

**Providers** — Bedrock now supports both non-streaming `invoke` and real streaming
`invoke-with-response-stream` with an AWS binary event-stream decoder (`BEDROCK_STREAM=1`), mapped
to text/tool/usage/finish events. Tested with synthesized event-stream frames.

**Transports** — SSE `/api/event` now filters `?types=` and emits keepalive frames; MCP gained an
HTTP/SSE client transport (`crates/mcp/src/sse.rs`); ACP streams `session/update` notifications as
text deltas arrive instead of only at the end.

**Parity** — copied all **136** upstream deviation documents into `parity/deviations/` and produced
`parity/DEVIATIONS-136.md` classifying every one (aligned / documented / not applicable because
there is no JS host or Luau VM / implemented). Added terminal control-character sanitization in the
renderer and a test asserting the register is complete.

**Verification** — `cargo test --workspace`: **67 tests pass, 0 warnings**. 267 `.rs` files,
~12,200 LOC.

## Honest parity estimate

Terminal CLI/TUI/agent behavior is now a **structural and functional near-clone** of the TS client,
but I would not claim 90% overall parity with the full v2.4.1 repository:

- Web/desktop/vscode surfaces are out of scope (a large fraction of the TS LOC).
- Many deep TS behaviors remain simplified: full effect runtime, all ~40 tree-sitter grammars,
  complete provider catalogs per vendor, MCP HTTP transports on the server side, the full drizzle
  schema, and the fine-grained TUI edge cases in the deviation register.
- Most of the 136 deviations are classified/documented, not individually reimplemented; many are
  specific to the upstream Rust client's JS host and cannot apply here.

Recommended next step toward real 90%: expand the provider/model catalog and port the remaining
session-runner semantics (prompt caching, subagent reporting, full permission rules), then add
recorded TS server responses to replace self-generated golden fixtures.
