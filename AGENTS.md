# AGENTS.md — opencode-rs

Rust port of OpenCode (TypeScript + Bun). Read this file before changing anything.

## ⚠️ FROZEN CODE — do not modify without explicit approval

The opencode.ai **free-tier models** (`opencode/beam-free`, `opencode/hy4-flash-free`,
`opencode/big-pickle`, and every other `*-free` model) only work because the Rust client
impersonates the real Bun-based TS opencode at three layers:

1. **TLS fingerprint** — `crates/fetch/` (the `opencode-fetch` crate; BoringSSL via the
   `boring` crate with the `pq-experimental` feature)
2. **Wire headers / body** — `crates/ai/src/provider/openai.rs` and
   `crates/core/src/session/prompt.rs`
3. **System prompt shape** — `crates/core/src/session/context.rs`

A change to any of these can silently break every free model with
`HTTP 429 FreeUsageLimitError`. **Do not touch the files above, their Cargo feature
flags (`boring = { version = "4", features = ["pq-experimental"] }`), or the constants
documented in "Free-model access contract" below, unless the task explicitly says so.**
If you must touch them, re-run the free-model verification afterwards (see the end of
this file). A pre-change backup of the fetch layer exists at `bunfetch.rs.backup`.

---

## Free-model access contract

Everything below was reverse-engineered from the real TS opencode v2.2.0 (Bun 1.4.x)
and verified against the live backend. An independent client that follows this
contract byte-for-byte can reach the free models without this codebase.

### 1. Endpoint

```
POST https://opencode.ai/inference/openai/v1/chat/completions   (streaming SSE)
GET  https://opencode.ai/inference/openai/v1/models             (model catalog)
```

Auth is a static token: `Authorization: Bearer public`. There is no per-user key for
free models.

### 2. TLS fingerprint (the hard part)

Cloudflare in front of opencode.ai gates on the TLS ClientHello. The hello must match
**Bun 1.4.x** — JA4 `t13d17131_5b57614c22b0_8ead3c2f989e`. Concretely, in BoringSSL:

- TLS stack: **BoringSSL**, built from the `boring` crate v4 with feature
  `pq-experimental` (that feature is what exposes the post-quantum group below; the
  vanilla build's ClientHello is byte-different and gets 429'd).
- ALPN: `http/1.1` only (`\x08http/1.1`). No h2.
- Min protocol version: TLS 1.2.
- Supported groups (in this order): `X25519MLKEM768:X25519:P-256:P-384`
  (`X25519MLKEM768` = group `0x11ec`, the ML-KEM hybrid — requires `pq-experimental`).
- Signature algorithms (in this order): `ecdsa_secp256r1_sha256`,
  `rsa_pss_rsae_sha256`, `rsa_pkcs1_sha256`, `ecdsa_secp384r1_sha384`,
  `rsa_pss_rsae_sha384`, `rsa_pkcs1_sha384`, `rsa_pss_rsae_sha512`,
  `rsa_pkcs1_sha512`, `ed25519`, `ecdsa_secp521r1_sha512`, **ECDSA-SHA1 as the raw
  number `0x0201`**. Note: BoringSSL's own `SSL_SIGN_ECDSA_SHA1` constant is `0x0203`
  (TLS-1.3 numbering); Bun advertises `0x0201` (OpenSSL numbering). Using the constant
  instead of the raw value changes the hello bytes and fails the gate.
- Extensions: include `status_request` (OCSP stapling) and `signed_cert_timestamps`
  (SCTs). No padding, no post-handshake auth, nothing else out of the ordinary.
- CA bundle: honor `SSL_CERT_FILE` (default `/etc/ssl/certs/ca-certificates.crt`).
- Reference implementation: `crates/fetch/src/lib.rs::tls_connector()`. The
  ClientHello was verified byte-identical to Bun's (only SNI and the ephemeral
  key share differ, which is inherent).

**Trap: TLS proxies.** Any MITM/HTTPS proxy (or any client whose TLS stack is not
Bun/BoringSSL with the settings above — Node, plain curl, reqwest/rustls, Go) gets
`429 FreeUsageLimitError` even with a byte-perfect body. Debug against the real
endpoint directly, never through an intercepting proxy.

### 3. HTTP headers

Sent on every `/chat/completions` call (values shown for the `opencode` provider):

```
authorization: Bearer public
content-type: application/json
accept: */*
user-agent: opencode/latest/2.2.0/cli
x-opencode-client: cli
x-opencode-session: <registered session id>
x-opencode-session-id: <registered session id>
x-session-affinity: <registered session id>
x-session-id: <registered session id>
x-opencode-project: <project id, e.g. "global">
```

All four session headers carry the same session id. The project id is `global` or a
stable per-repo hash (see `crates/core/src/project.rs`).

### 4. Request body

OpenAI chat-completions shape:

```json
{
  "model": "beam-free",
  "messages": [ { "role": "system", "content": "<system prompt, see §5>" },
                { "role": "user", "content": "..." } ],
  "stream": true,
  "stream_options": { "include_usage": true },
  "max_completion_tokens": <the model's output-token limit, e.g. 131072>,
  "tools": [ { "type": "function", "function": { "name": "...", "description": "...", "parameters": { ... } } } ]
}
```

Rules the backend enforces (violations → 429):

- `tools` must be **non-empty**. An empty tools array is rejected.
- The system message content must contain the **`<env>` block** (§5). This is the
  only hard requirement on the prompt text; everything else in it is not checked —
  but keep the TS shape for behavioral parity.

### 5. System prompt — the `<env>` block (gate requirement)

The backend rejects requests whose system prompt lacks a TS-shaped environment block.
Minimal accepted form:

```
<env>
  Working directory: /some/path
</env>
```

The real TS shape (what this port sends — `crates/core/src/session/context.rs`):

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

The full TS v2.2.0 system prompt (verified shape, joined with `\n`, no trailing
newline) is:

1. static harness template with conditional tool-guidance bullets (shell → 2
   bullets, write → 1, edit → 1, by direct-tool name),
2. `# Your Model` block (`- Name:` = display name from the model catalog,
   `- Provider ID:`, `- Model ID:`),
3. instruction entries joined `\n\n`: AGENTS.md files (`Instructions from: <path>` +
   raw file content), then `Today's date: <EEE MMM d yyyy, local time, day not
   zero-padded>` + the env block,
4. worktree note (`When you create a worktree outside the current working directory
   and intend to use it as your primary working directory, consider using
   `execute` to call `tools.opencode.session_move` ...`).

### 6. Session registration

Session ids (`ses_...`) must be **registered** — i.e. created by a real opencode
server via its `POST /api/session` flow (the server registers the session with the
backend). Fabricated/never-registered ids get `429 FreeUsageLimitError` even with a
perfect body and headers.

### 7. Other observed behavior

- `retry-after` on a 429 can be huge (up to ~midnight UTC); it reflects the
  free-tier daily window, not an immediate retry hint.
- Server-side model flakiness exists on free models: SSE streams sometimes end
  without a terminal chunk. TS retries with "OpenAI Chat stream ended without
  finish_reason"; `crates/ai/src/provider/openai.rs` mirrors that (error → retry).
- The streaming response is standard OpenAI SSE (`chat.completion.chunk`); tool
  calls arrive as `delta.tool_calls` chunks (index-keyed, arguments split across
  chunks). Accumulate per `index`; do **not** double-accumulate arguments if your
  event bus also accumulates.

### 8. Verification protocol (run after touching anything above)

```sh
# 1. build + tests
cargo test --workspace

# 2. live check, direct (NO proxy env vars!)
OPENCODE_NO_FALLBACK=1 ./target/release/opencode run "Reply with exactly: pong"
# expect exactly: pong   (a 429/400 here = the contract is broken)
```

For deeper diagnosis, capture the outgoing request and replay it from Bun
(`bun -e 'fetch(...)'`), which has the ground-truth fingerprint: if Bun + our body
returns 200 while our client returns 429 → TLS layer; if both 429 → body/headers
layer; if our client 200 but the server flow fails → provider/session layer.
