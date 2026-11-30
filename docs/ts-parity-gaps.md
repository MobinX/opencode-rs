# TS v2.2.0 parity gaps in the Rust port

This is the work inventory for making `opencode-rs` behave like the **installed TypeScript
opencode v2.2.0** (`/home/ubuntu/.opencode/bin/opencode`, `opencode v2.2.0`), end to end.

All observations were made on 2026-11-30 against a fake git project
(`/tmp/opencode-feature-test`) with `.opencode/opencode.json` selecting
`opencode/hy4-flash-free`. The Rust server ran on port 4187; TS ran isolated on port 4188
with `OPENCODE_SERVER_PASSWORD=comparepass`. Both reached the free tier successfully, so
**none of these gaps affect free-model access** — they are CLI/API/parity differences.

Priority: **P0** = user-facing behavior, **P1** = API response shape, **P2** = metadata fidelity.

---

## GAP-01 (P0) — `run` treats a positional prompt as the project directory

**Observed**

* TS: `opencode run --model opencode/hy4-flash-free "Reply with exactly: TS-POS"` → prints `TS-POS`;
  TS `run --help` documents `message... string  Message to send (optional)`.
* Rust: `opencode run --model opencode/hy4-flash-free "Say hi"` → prints `Hi! 👋`, but the
  created session has `location.directory = "Say hi"` (a non-existent path). The model answers
  because the directory only appears in the system prompt; filesystem tools would operate in
  a bogus directory. Rust needs `--prompt "..."` to work correctly.

**Root cause**

`crates/cli/src/run/run.rs::Options::from_parsed()` takes `parsed.positional.first()` as the
project directory (lines 29-33), while `prompt_text()` reuses the same positional list (75-80).
TS distinguishes the default/TUI command's directory argument from `run`'s message argument.

**Fix**

For the `run` subcommand, treat all positionals as the message and keep `directory` from
`current_dir()` (or an explicit directory flag). Leave the default/TUI command's directory
behavior intact. Add a regression test asserting `run "hello"` yields
`location.directory == cwd` and prompt text `hello`.

**Verify**

Compare Rust and TS `run --model … "Reply with exactly: X"` and inspect the created session's
`location.directory` through `GET /api/session/:id`.

---

## GAP-02 (P0) — extra/absent `run` flags

**Observed**

* Rust accepts `--prompt`, `--worktree[=name]`, `--archived` on `run`.
* TS v2.2.0 rejects them: `Unrecognized flag: --worktree in command opencode run`.
* TS exposes `--auto` on `run`; Rust only has the global `--auto`/`--yolo` aliases.
* TS `--model` accepts `provider/model#variant`; Rust's `Config::model()` splits only on `/`.

**Fix**

Align `crates/cli/src/commands/commands.rs::run` flags with TS: remove `--prompt`,
`--worktree`, `--archived`; add run-local `--auto`; support `#variant` in model parsing
(`crates/config/src/config.rs::model()` returns an optional variant or keeps it in the id).
Remove or gate `worktree_directory()` (`run.rs:227-255`) accordingly. Worktree creation remains
available through `POST /api/worktree` and the native `opencode` tool (`session_move` note).

**Risk**

This removes a convenience feature that was exercised earlier. It is required for strict
parity; decide explicitly if a Rust-only extension should be kept behind a separate flag.

**Verify**

`opencode run --help` output matches TS; `run --worktree=x` fails identically.

---

## GAP-03 (P1) — `/api/info` differs

**Observed**

```text
RUST: {"version":"2.2.0","pid":...,"hostname":...,"urls":[],
       "paths":{"tmp":"/tmp"},"capabilities":{"persistentPty":true}}
TS:   {"version":"2.2.0","pid":...,"hostname":...,"urls":["http://127.0.0.1:4188"],
       "paths":{"tmp":"/tmp/opencode"},"capabilities":{"persistentPty":true}}
```

**Fix** — `crates/server/src/api.rs:425-434`: populate `urls` from the bound listener/service
URL and use the same approved temp dir (`/tmp/opencode`, created if absent) as TS.

**Verify** — start both servers and diff `/api/info` ignoring `pid` and port number.

---

## GAP-04 (P1) — `/api/config` response shape

**Observed**

Rust wraps in `{data:[…]}`, reports `cwd` as the directory entry, uses a null document path,
and serializes the model as a string:

```json
{"data":[{"type":"directory","path":"/tmp/opencode-feature-test"},
         {"type":"document","path":null,"info":{"model":"opencode/hy4-flash-free",…}}]}
```

TS returns a **raw array** with global config dir, the project config file path, the project
`.opencode` dir, and a structured model:

```json
[{"type":"directory","path":"<XDG config>/opencode"},
 {"type":"document","path":"/tmp/opencode-feature-test/.opencode/opencode.json",
  "info":{"model":{"providerID":"opencode","model":"hy4-flash-free"}}},
 {"type":"directory","path":"/tmp/opencode-feature-test/.opencode"}]
```

**Fix** — `crates/server/src/handlers/config.rs::get()` + route `api.rs:466` (`wire::raw`
instead of `wire::data`); discover global/project config paths via `opencode_util::paths`;
emit `model` as `{providerID, model}`. Keep `config.set()` updating the store consistently.

**Verify** — diff `/api/config` from both servers with the same project config.

---

## GAP-05 (P1) — `/api/agent` names and descriptions

**Observed**

```text
RUST: {"id":"build","name":"build","description":"Default agent", …}
TS:   {"id":"build","name":"Build","description":"The default agent. Executes tools based on configured permissions.", …}
```

Rust also uses short descriptions for `plan`/`general`.

**Fix** — `crates/server/src/handlers/agent.rs::agent_info()` / `agents()`: pass display name
separately from id and use TS's exact description strings. Probe TS for `plan` and `general`
before editing to capture their exact text.

**Verify** — diff `GET /api/agent` and `GET /api/agent/build` from both servers.

---

## GAP-06 (P1) — `/api/worktree` requires `projectID`

**Observed**

* Rust: `GET /api/worktree` without query → `200` with
  `[{"directory":"<root>","strategy":"git"},…]`, including git worktrees discovered from
  `git worktree list --porcelain`.
* TS: same request → `400 InvalidRequestError` / `Missing key at ["projectID"]`, `kind:"Query"`.
  With `?projectID=<id>` TS returned `[{"directory":"/tmp/opencode-feature-test"}]` (no
  `strategy` field, root only).

**Fix** — `crates/server/src/api.rs:587-600`: require the `projectID` query param and return
TS's `InvalidRequestError` when missing. Align `handlers/worktree.rs::list()` output with TS's
inventory semantics (confirm whether TS lists only the current project root or also registered
worktrees after `POST /api/worktree`).

**Verify** — missing param fails identically; with param both servers list the same entries.

---

## GAP-07 (P1) — `/api/project` row shape

**Observed**

```text
RUST: {id, worktree, canonical, name, vcs, time:{created}, sandboxes}
TS:   {id, canonical, vcs, time:{created,updated,active}, sandboxes}
```

TS omits `worktree` and `name` and includes `updated`/`active` timestamps.

**Fix** — `crates/server/src/handlers/project.rs::project_values()`. Keep `project.patch`
working by updating canonical without relying on the removed fields; store `updated`/`active`
in the project row rather than recomputing `now_ms()` on every list call.

**Verify** — diff `/api/project` after a session is created in both servers.

---

## GAP-08 (P1) — prompt body must require `text`

**Observed**

Rust `POST /api/session/:id/prompt` accepts both `{"text":"…"}` and
`{"parts":[{"type":"text","text":"…"}]}`. TS rejects the latter:

```json
{"_tag":"InvalidRequestError","message":"Missing key\n  at [\"text\"]","kind":"Payload"}
```

**Fix** — `crates/server/src/handlers/message.rs:137-150`: require `body.text`, return the
TS `InvalidRequestError` payload when absent. Update any internal callers/tests that use
`parts`. (Rust's leniency is harmless for access but breaks strict parity and error shapes.)

**Verify** — replay both bodies against both servers and compare status + error JSON.

---

## GAP-09 (P2) — assistant message metadata is much thinner in Rust

**Observed (TS assistant message)**

```json
{
  "type": "assistant",
  "agent": "build",
  "model": {"id":"hy4-flash-free","providerID":"opencode","variant":"default"},
  "content": [
    {"type":"reasoning","text":"The user wants me to reply with exactly \"TS-PONG\".",
     "native": {"reasoningField":"reasoning","reasoningDetails":[…]}, "time":{…}},
    {"type":"text","text":"TS-PONG"}
  ],
  "snapshot": {"start":"…","end":"…","files":[]},
  "finish": "stop", "rawFinish": "stop",
  "tokens": {"input":15670,"output":5,"reasoning":13,"cache":{"read":1024,"write":0}}
}
```

Rust returns no reasoning part, no `variant`, no `rawFinish`, a `snapshot` without `files`,
and all token counts zero.

**Root cause**

`opencode_ai::Event` already has `ReasoningDelta` and `Usage`, and
`crates/core/src/session/prompt.rs:140-176,221-272` already handles them and builds
`Part::Reasoning`, `raw_finish`, and `TokenUsage`. The gap is mainly that
`crates/ai/src/provider/openai.rs::stream()` ignores `delta.reasoning` / `reasoning_content`
and the terminal `usage` chunk, plus two schema omissions.

**Fix**

1. In frozen `crates/ai/src/provider/openai.rs`, parse `delta.reasoning` (and
   `reasoning_content` as fallback) → `Event::ReasoningDelta`; parse the usage-only chunk
   (`choices` empty, `usage` present) → a detailed usage event carrying `prompt_tokens`,
   `completion_tokens`, `completion_tokens_details.reasoning_tokens`, and
   `prompt_tokens_details.cached_tokens`. Keep headers/body/TLS untouched.
2. Extend `Event::Usage` (or add a detailed variant) to carry reasoning/cache counts; update
   `prompt.rs` accumulation and the few other constructors (bedrock, tests).
3. Add `variant: Option<String>` to `crates/protocol/src/types.rs::Model` (6 constructors) and
   set `"default"` for the free model in `prompt.rs`.
4. Stop skipping empty `Snapshot.files` in `crates/protocol/src/types.rs` so `"files":[]`
   is emitted.
5. Preserve the real `raw_finish` from the provider instead of hardcoding `"stop"`.

**Risk**

`openai.rs` and `prompt.rs` are frozen by `AGENTS.md`; this gap is the reason to touch them.
Re-run the full free-model verification immediately (see below).

**Verify** — prompt both servers with the same text and diff the assistant message, ignoring
ids/timestamps/snapshot hashes.

---

## GAP-10 (P1) — `opencode api` does not authenticate

**Observed**

```text
RUST: opencode api --server http://127.0.0.1:4187 GET /api/info
      → RequestError: 401 {"_tag":"UnauthorizedError","message":"Unauthorized"}
TS:   reads the service password automatically and returns 200.
```

**Root cause**

`crates/cli/src/commands/handlers/api.rs::handler()` builds `Client::new(url)` with no auth;
`session.rs::protocol_client()` (line 155-162) does the same. `opencode_protocol::Client`
already has `with_basic_auth()` (`crates/protocol/src/client.rs:27-31`).

**Fix** — load `state_dir()/service.json`'s `password` and call `with_basic_auth("opencode",
password)` in both places; mirror TS's behavior when no password is configured. Prefer a
shared helper in the CLI crate so all protocol clients use it.

**Verify** — `opencode api --server <protected server> GET /api/info` → 200; also verify
unprotected servers still work.

---

## Related observations (not separate gaps)

* The MCP `obscura` server fails to connect (`Json: EOF while parsing a value`) on every CLI
  invocation. This comes from the global config plugin, not the port or free tier.
* `Config::load()` defaults to `anthropic/claude-sonnet-4-5`; any test must pass
  `--model opencode/<free>` or set `model` in the project config.
* Free-tier access itself is identical: both clients got `200` and produced the requested
  text. Every item above is independent of the fingerprint contract in
  `docs/free-tier-access.md`. See section 13 there for the original comparison table.

---

## Recommended execution order

1. GAP-01 + GAP-02 (CLI surface) — highest user-visible impact.
2. GAP-10 (CLI auth) — small, unblocks scripted API use.
3. GAP-03…GAP-08 (HTTP shapes) — mechanical, testable with the two servers side by side.
4. GAP-09 (message richness) — largest; touches frozen files, do last and re-verify first.

After each step:

```sh
cargo test --workspace
cargo build --release
env -u HTTP_PROXY -u HTTPS_PROXY -u http_proxy -u https_proxy \
  -u ALL_PROXY -u all_proxy OPENCODE_NO_FALLBACK=1 \
  ./target/release/opencode run --model opencode/hy4-flash-free "Reply with exactly: pong"
# expect exactly: pong
```

Then repeat the side-by-side TS comparison from section 13 of `docs/free-tier-access.md`.
