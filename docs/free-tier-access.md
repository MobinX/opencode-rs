# How this Rust port reaches the OpenCode free-tier models

This document is the complete, reproducible description of how `opencode-rs` accesses the
`*-free` models on `opencode.ai` without a user API key. It records the reverse-engineered
contract, the exact code paths that implement it, live ablation evidence, failure modes,
and the change policy for the frozen files involved.

Everything below was verified against the live endpoint on **2026-11-30** from
`/home/ubuntu/opencode-rs` with no proxy environment variables set.

---

## 1. Executive summary

The free tier is guarded by **two independent gates** that fail with different errors:

| Gate | Checks | Failure |
| --- | --- | --- |
| **Client fingerprint** (shape gate) | `User-Agent` ≥ `opencode/1.18`, `x-opencode-session` id shape, `stream: true`, non-empty `tools` | `403 FreeTierError` |
| **Runtime fingerprint** (stack gate) | Outbound **TLS ClientHello** matching Bun's, a TS-shaped **`<env>` block** in the system prompt, and a valid session-id shape | `429 FreeUsageLimitError` |

The `429` is deliberately misleading. Its message — *"Free usage limit reached. Free models
work in OpenCode…"* — suggests a quota, but it is returned for fingerprint failures as
well. The `retry-after` header can be enormous (observed: `77269` seconds ≈ 21.5 hours),
which is the free-tier daily window, **not** a short retry hint.

Real TypeScript opencode passes because it is **Bun** (correct TLS hello) and always builds
the TS system prompt (correct `<env>` block). This Rust port passes because it deliberately
impersonates both at three layers:

1. TLS fingerprint — `crates/fetch/src/lib.rs`
2. HTTP/wire shape — `crates/ai/src/provider/openai.rs` + `crates/core/src/session/prompt.rs`
3. System-prompt shape — `crates/core/src/session/context.rs`

A change to any of these can silently break every free model. They are **frozen** by
`AGENTS.md`.

---

## 2. Endpoint and authentication

```
POST https://opencode.ai/inference/openai/v1/chat/completions   (streaming SSE)
GET  https://opencode.ai/inference/openai/v1/models             (model catalog)
```

* Auth is a **static token**: `Authorization: Bearer public`. There is no per-user key for
  free models. The Rust provider substitutes `public` when `OPENCODE_API_KEY` is unset
  (`crates/ai/src/provider/openai.rs:55-57`), and `base_url()` defaults to the endpoint
  above (`:20-35`).
* Override env vars: `OPENCODE_BASE_URL`, `OPENCODE_API_KEY`, plus per-provider
  `provider_base_url` from config.
* Session ids (`ses_…`) are **fabricated locally**, not obtained from a login flow (see §6).

---

## 3. Layer 1 — TLS ClientHello fingerprint

`crates/fetch/src/lib.rs::tls_connector()` (lines 489-534) builds a BoringSSL connector
whose hello is byte-identical to Bun 1.4.x — JA4
`t13d17131_5b57614c22b0_8ead3c2f989e`. Every setting here is load-bearing:

| Setting | Exact value | Why |
| --- | --- | --- |
| TLS stack | BoringSSL via `boring` v4, feature `pq-experimental` (`crates/fetch/Cargo.toml:8`) | The feature exposes the ML-KEM hybrid group; vanilla BoringSSL produces a byte-different hello |
| ALPN | `http/1.1` only (`\x08http/1.1`) | Bun offers no h2 |
| Min protocol | TLS 1.2 | Bun's floor |
| Supported groups | `X25519MLKEM768:X25519:P-256:P-384` | `X25519MLKEM768` (0x11ec) must be first |
| Signature algorithms | `ecdsa_secp256r1_sha256`, `rsa_pss_rsae_sha256`, `rsa_pkcs1_sha256`, `ecdsa_secp384r1_sha384`, `rsa_pss_rsae_sha384`, `rsa_pkcs1_sha384`, `rsa_pss_rsae_sha512`, `rsa_pkcs1_sha512`, `ed25519`, `ecdsa_secp521r1_sha512`, then raw `0x0201` | BoringSSL's `SSL_SIGN_ECDSA_SHA1` is `0x0203` (TLS-1.3 numbering); Bun advertises `0x0201` (OpenSSL numbering). Using the constant changes the hello and fails the gate |
| Extensions | `status_request` (OCSP stapling) + `signed_cert_timestamps` (SCTs); no padding, no post-handshake auth | Matches Bun's extension set |
| CA bundle | `SSL_CERT_FILE` or `/etc/ssl/certs/ca-certificates.crt` | Server verification; TLS itself is direct |

`send_once()` (lines 536-717) terminates TLS with `tokio_boring::connect(config, &host,
stream)`, serializes the request head, and reads the response.

### The proxy trap

Any **MITM / HTTPS proxy** in front of this connection replaces the client hello with the
proxy's stack (or forces a different fingerprint) and gets `429`, even with a byte-perfect
body. Verified live:

* `curl` (OpenSSL TLS): `429`
* Node/`fetch` (undici): `429` (also reported by `jcleng/opencode-free-provider`)
* Bun `fetch`: `200`
* This crate's BoringSSL client: `200`

Always debug the real endpoint directly with no `HTTP_PROXY`/`HTTPS_PROXY`/`ALL_PROXY`
and no intercepting proxy.

---

## 4. Layer 2 — HTTP request shape

### 4.1 Wire headers

Built in `crates/ai/src/provider/openai.rs:117-138`, serialized in
`crates/fetch/src/lib.rs:614-641`. For the `opencode` provider:

```
authorization: Bearer public
content-type: application/json
accept: */*
user-agent: opencode/latest/2.2.0/cli
x-opencode-client: cli
x-opencode-project: <project id>
x-opencode-session: <session id>
x-opencode-session-id: <session id>
x-session-affinity: <session id>
x-session-id: <session id>
```

All four session headers carry the **same** id. `host` is injected automatically by the
fetch layer (first header on the wire); `content-length` is computed from the body; the
head is terminated by `connection: close`.

**Header casing/order is not fingerprinted.** This was ablated explicitly: the same
request with Title-Case names and with lowercase names both returned `200` from the real
endpoint. `HeaderMap::insert()` at `HEAD` lowercases names, which is correct and sufficient.
(A prior uncommitted experiment that preserved caller casing and honored an explicit
`Connection: keep-alive` was based on a false premise and broke response-body reads —
see §9. It was reverted.)

### 4.2 Request body

`crates/ai/src/provider/openai.rs:78-110`:

```json
{
  "model": "hy4-flash-free",
  "messages": [
    { "role": "system", "content": "<system prompt, see §5>" },
    { "role": "user", "content": "..." }
  ],
  "stream": true,
  "stream_options": { "include_usage": true },
  "max_completion_tokens": 131072,
  "tools": [
    { "type": "function",
      "function": { "name": "...", "description": "...", "parameters": {...} } }
  ]
}
```

Rules enforced by the backend:

* `stream` must be `true` (a `false` value is rejected by the client-fingerprint gate).
* `tools` must be **non-empty**. An empty array is rejected. The older
  `jcleng/opencode-free-provider` README says all four of `bash`/`glob`/`grep`/`read`
  are mandatory; live testing on the current backend showed this Rust client's tool set
  (`shell`, `read`, `write`, `edit`, `glob`, `grep`, …) returns `200`, so that specific
  requirement has relaxed or is version-dependent.
* `max_completion_tokens` is taken from the cached model catalog
  (`crates/core/src/session/prompt.rs:365-377`); when unavailable the code uses `4096`.
* Tool-call turns must carry `tool_calls` / `tool_call_id` on the wire, otherwise the
  API rejects the request (`openai.rs:66-76`).

### 4.3 Streaming response handling

`crates/ai/src/provider/openai.rs:145-202` parses standard OpenAI SSE
(`chat.completion.chunk`):

* Text arrives as `delta.content` → `Event::TextDelta`.
* Tool calls arrive as index-keyed `delta.tool_calls` chunks; arguments are split across
  chunks and accumulated **per index** into `BTreeMap<usize, (id, name, arguments)>`.
  Do **not** double-accumulate arguments if the event bus also accumulates.
* Complete calls are flushed **before** the terminal `finish_reason` chunk, because the
  consumer stops on `Finish`.
* If the SSE stream closes with no `finish_reason`, the provider errors with
  `"OpenAI Chat stream ended without finish_reason"`; `crates/core/src/session/runner/retry.rs`
  retries with exponential backoff (default 2 attempts, 100 ms × attempt) and, unless
  `OPENCODE_NO_FALLBACK=1`, switches to the offline mock provider.

---

## 5. Layer 3 — system prompt and the `<env>` block

`crates/core/src/session/context.rs:16-119` reproduces TS opencode v2.2.0's prompt as four
parts joined with `\n`, with **no trailing newline**:

1. **P1** static harness template with conditional tool-guidance bullets (shell → 2,
   write → 1, edit → 1).
2. **P2** `# Your Model` block: `- Name:`, `- Provider ID:`, `- Model ID:`.
3. **P3** instruction text: AGENTS.md files (`Instructions from: <path>` + raw content),
   then `Today's date: <EEE MMM d yyyy>` and the builtins entry, joined with `\n\n`.
4. **P4** worktree note.

The builtins entry is the hard gate requirement:

```
Here is some useful information about the environment you are running in:
<env>
  Working directory: <session working directory>
  Workspace root folder: <nearest ancestor with .git or .hg, else the working directory>
  Is directory a git repo: yes|no
  Platform: linux
  Prefer /tmp/opencode over generic system temporary directories such as /tmp; it is pre-created and approved for external access.
</env>
```

The backend rejects a system prompt lacking a TS-shaped `<env>` block with **429**, even
when the TLS hello is perfect. Ablation results:

| TLS | `<env>` block | Result |
| --- | --- | --- |
| Bun | present | **200** |
| Bun | removed | **429** |
| Rust BoringSSL | present | **200** |
| Rust BoringSSL | removed | **429** |

The minimal accepted form is `<env>\n  Working directory: /some/path\n</env>`, but this
port keeps the full TS shape for behavioral parity. `build_request()`
(`crates/core/src/session/prompt.rs:375-381`) is the single call site that injects it.

---

## 6. Session ids — shape, not registration

`crates/util/src/lib.rs::uid("ses")` → `crates/util/src/identifier.rs::create(true, now_ms())`.

```
ses_ + 12 lowercase hex + 14 base62 chars     (30 chars total)
```

* The hex prefix encodes `~(timestamp_ms * 0x1000 + counter)` truncated to 48 bits
  (bitwise complement gives descending/newest-first order).
* The counter increments within the same millisecond and resets when the millisecond
  changes; the low 12 bits are `0xfff - counter`.
* The tail is 14 random base62 characters.

Live tests corrected two earlier assumptions:

1. **Registration is not required.** A freshly fabricated id minted locally with a valid
   lowercase-hex shape returned `200`. `AGENTS.md` §6 ("must be registered by a real
   opencode server") is not enforced by the current backend.
2. **Shape is enforced, and failures surface as 429.** The same id with an **uppercase**
   hex prefix returned `429` (the older upstream proxy repo reported `403` for this case —
   the error class has changed).

---

## 7. Live ablation matrix (2026-11-30)

All requests used `model: beam-free`, `stream: true`, a non-empty tool array, and the
`opencode/latest/2.2.0/cli` user agent unless noted.

| # | Client / mutation | Result |
| --- | --- | --- |
| 1 | `curl` to real endpoint, perfect body + headers | `429`, `retry-after: 77269`, `FreeUsageLimitError` |
| 2 | Bun `fetch`, **identical bytes** to #1 | `200` (SSE with `chatcmpl-…`) |
| 3 | Rust client at `HEAD`, valid body + `<env>` | `200`, complete SSE body |
| 4 | Rust client, Title-Case header names | `200` |
| 5 | Rust client, lowercase header names | `200` |
| 6 | Bun, `<env>` removed from system prompt | `429` |
| 7 | Rust, `<env>` removed from system prompt | `429` |
| 8 | Bun, fresh locally minted lowercase-hex `ses_` id | `200` |
| 9 | Bun, same id with uppercase hex prefix | `429` |
| 10 | Bun/Rust, tool set `shell/read/write/edit` | `200` |
| 11 | `opencode run --model opencode/hy4-flash-free "Reply with exactly: pong"` | `pong` |
| 12 | `opencode run --model opencode/hy4-flash-free "Say hi"` | `Hi! 👋` |

Conclusion: the decisive factors are **TLS hello**, **`<env>` presence**, and **session-id
shape**. Header casing and specific tool names are not decisive on the current backend.

---

## 8. Comparison with `jcleng/opencode-free-provider`

That repo is a local OpenAI-compatible proxy that relays to the same endpoint. Its findings
align on the important parts:

* It must run with **Bun**; under Node every chat request gets `429` because of the TLS
  client hello ("two gates, not one").
* It injects an `<env>` block into every upstream body (`injectOpencodeSystemEnv`), and a
  request without it flips back to `429`.
* It generates the session fingerprint in pure JS rather than shelling out to opencode.

Differences observed against today's backend:

* It reports bad id shapes and missing tools as `403`; we observe bad shape as `429`.
* It says all four of `bash`/`glob`/`grep`/`read` are mandatory; this client's
  `shell/read/write/edit` set passes.
* It advertises `opencode/latest/2.0.22/cli`; this port uses `opencode/latest/2.2.0/cli`,
  matching TS v2.2.0.

The practical lesson is the same: an independent client can reach the free models only by
reproducing Bun's TLS fingerprint **and** the TS prompt/session shape. This port does both
natively, so no proxy is needed.

---

## 9. Failure modes and diagnostics

| Symptom | Likely cause | Fix |
| --- | --- | --- |
| `429 FreeUsageLimitError` on every call | TLS hello is not Bun-shaped (curl, Node, rustls, MITM proxy) | Use this crate's fetch client; remove proxy env vars |
| `429` with a perfect TLS hello | `<env>` block missing/truncated in the system prompt | Use `context::build()`; never replace the system prompt wholesale |
| `429` only for one session id | Malformed `ses_` id (uppercase hex, wrong tail length) | Mint ids with `uid("ses")` |
| `403 FreeTierError` | Client-shape gate: bad UA, `stream: false`, empty `tools` | Keep provider defaults |
| `MissingCredentials: ANTHROPIC_API_KEY` | Config default is `anthropic/claude-sonnet-4-5` when no model is set | Pass `--model opencode/<id>` or set `model` in config |
| Stream ends with no `finish_reason` | Server-side flakiness | Retry logic in `retry.rs` already mirrors TS |
| Request gets `200` but body read hangs | Response opened with `Connection: keep-alive` while body has no length/chunk terminator | Keep `connection: close` (frozen `HEAD` behavior) |

`retry-after` on a `429` can be up to ~midnight UTC; it reflects the free-tier daily window,
not an immediate retry hint.

---

## 10. Verification protocol

Run this after touching any frozen file:

```sh
cargo test --workspace
cargo build --release
env -u HTTP_PROXY -u HTTPS_PROXY -u http_proxy -u https_proxy \
  -u ALL_PROXY -u all_proxy \
  OPENCODE_NO_FALLBACK=1 \
  ./target/release/opencode run --model opencode/hy4-flash-free "Reply with exactly: pong"
# expect exactly: pong
```

The `--model` flag is required in this environment because `~/.config/opencode/opencode.json`
has no `model` key, so `Config::load()` falls back to Anthropic
(`crates/config/src/config.rs:32,64`).

For deeper diagnosis, replay the outgoing request from Bun (`bun -e 'fetch(...)'`):

* Bun + our body returns `200` but our client returns `429` → TLS layer.
* Both return `429` → body/header/prompt/session layer.
* Our client returns `200` but the server flow fails → provider/session layer.

---

## 11. Frozen code map and change policy

`AGENTS.md` freezes:

| Path | Role |
| --- | --- |
| `crates/fetch/` | TLS fingerprint + HTTP wire serialization |
| `crates/ai/src/provider/openai.rs` | Headers/body for the OpenAI-compatible provider |
| `crates/core/src/session/prompt.rs` | Request assembly, tools, retries |
| `crates/core/src/session/context.rs` | System-prompt `<env>` block |

Plus the Cargo feature `boring = { version = "4", features = ["pq-experimental"] }` and the
constants documented in `AGENTS.md` §§2-6. A pre-change backup of the fetch layer exists at
`bunfetch.rs.backup`.

**Policy:** do not edit these without explicit approval. If you must, re-run §10
immediately. The history of this repo shows that well-intentioned "parity" edits to header
casing and `Connection` handling produced a `200`-then-hang regression, not a fingerprint
fix; the frozen `HEAD` version is verified working.

---

## 12. What made it possible

1. The backend's gate is a **fingerprint check**, not an account check: `Bearer public` is
   static and session ids are self-generated.
2. The TLS gate keys on the **ClientHello bytes**, which were captured from the real Bun
   binary and reproduced in BoringSSL by pinning ALPN, version floor, curve list,
   signature-algorithm list (including the raw `0x0201` oddity), and the two extra
   extensions. The `pq-experimental` feature is what makes the ML-KEM hybrid group
   available.
3. The prompt gate keys on the **`<env>` block**, reproduced by porting TS v2.2.0's
   prompt assembly verbatim, including date format, workspace-root resolution, and
   worktree note.
4. The session gate keys on the **id shape**, reproduced by porting TS `identifier.ts`
   exactly (descending hex prefix + base62 tail).
5. Together, these let an independent Rust client reach the same free models as the real
   TypeScript opencode, with no API key, no proxy, and no MITM.

---

## 13. Feature verification against the installed TypeScript opencode v2.2.0

The detailed, actionable inventory of every divergence found here lives in
[`docs/ts-parity-gaps.md`](ts-parity-gaps.md).

A fake git project was created at `/tmp/opencode-feature-test` with
`.opencode/opencode.json` selecting `opencode/hy4-flash-free`. The Rust server and the
installed TS binary (`/home/ubuntu/.opencode/bin/opencode`, `opencode v2.2.0`) were run
side by side on ports 4187 and 4188.

### Works identically (free model)

| Feature | Rust port | TS v2.2.0 |
| --- | --- | --- |
| `run --model opencode/<free>` | `pong` / `Hi! 👋` / `CLI-WT-PLAN` / `RESUME-OK` | `TS-POS` / `TS-CLI-WT` (worktree flag absent, see below) |
| `serve` + authenticated HTTP API | works | works (both use Basic auth) |
| `POST /api/session` with `model: {providerID:"opencode", id:"hy4-flash-free"}` | session created | identical shape |
| `POST /api/session/:id/prompt` | assistant reply from free model | identical reply, plus reasoning part |
| `GET /api/session/:id/message` | user/assistant/idle parts, `finish: stop` | same structure, richer fields |
| `POST /api/session/:id/agent` (`general`) | assistant recorded `agent: "general"` | supported |
| `POST /api/session/:id/fork` | child session with `parentID` | supported |
| `DELETE /api/session/:id` | deletes | deletes |
| `GET /api/event` SSE | first frame `server.connected` with stream uuid | same |
| `POST /api/worktree` + session in worktree | created, replied `WT-OK` | supported with `projectID` query |
| `opencode session list --format json` | rows with id/title/directory/parentID/updated | supported |
| `opencode models` | lists all `*-free` ids | same catalog |

### Observed divergences from TS v2.2.0

These are real parity gaps, not free-tier problems:

* **CLI prompt parsing.** TS `opencode run "message"` treats the positional as the message.
  The Rust parser treats the first positional as the *project directory* and requires
  `--prompt "message"`; otherwise the session's `location.directory` becomes the prompt text
  (e.g. `"Say hi"`).
* **`run --worktree`.** The Rust port accepts `--worktree[=name]` and creates a git worktree;
  TS v2.2.0 rejects the flag entirely (`Unrecognized flag: --worktree`).
* **`run --prompt` / `--archived`.** Present in the Rust port, absent in TS.
* **`GET /api/info`.** Rust: `urls: []`, `paths.tmp: "/tmp"`; TS:
  `urls: ["http://127.0.0.1:<port>"]`, `paths.tmp: "/tmp/opencode"`.
* **`GET /api/config`.** Rust returns `{"data":[…]}` with `info.model` as a string; TS returns
  a raw array with `info.model` as `{providerID, model}` and reports config file paths.
* **`GET /api/agent`.** Rust names/descriptions are `"build"` / `"Default agent"`; TS uses
  `"Build"` / `"The default agent. Executes tools based on configured permissions."`.
* **`GET /api/worktree`.** TS requires a `projectID` query parameter; Rust ignores it and
  always lists worktrees discovered from git.
* **`GET /api/project`.** Rust rows include `worktree` and `name`; TS rows include
  `updated`/`active` and omit those fields.
* **Prompt body leniency.** Rust accepts `{"parts":[{type:"text",text:…}]}`; TS rejects it
  with `Missing key at ["text"]` and requires `{"text":…}`.
* **Assistant message richness.** TS records a `reasoning` part, `model.variant: "default"`,
  `rawFinish`, `snapshot.files`, and real token counts; Rust records none of these and reports
  zero tokens.
* **`opencode api` auth.** The Rust CLI does not call `Client::with_basic_auth`, so against a
  password-protected server it returns `401`; TS reads the service password automatically.

None of these gaps affect free-model access itself: both clients get `200` from the endpoint
and produce the same requested text answer.
