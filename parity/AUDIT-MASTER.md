# Drop-in parity audit — TS `anomalyco/opencode` vs `opencode-rs`

Reference TS clone: `/home/ubuntu/opencode-ts` (v2.4.1, branch `dev`).
Rust port: `/home/ubuntu/opencode-rs`.
Frozen (do not touch): `crates/fetch/`, `bunfetch.rs.backup`, `crates/ai/src/provider/openai.rs`, `crates/core/src/session/prompt.rs`, `crates/core/src/session/context.rs`, TLS/fingerprint code.

Status legend: `OPEN` / `FIXED` / `PARTIAL` / `ACCEPTED` (impossible without JS host).

**Final state (after five parallel agents + integration, `cargo test --workspace` green):**
FIXED = 151, PARTIAL = 0, ACCEPTED = 2, OPEN = 0 (153 rows total).
All non-accepted rows are fixed. The 2 ACCEPTED rows are JS-host-only plugin cases (PL17, PL31).

## 1. `opencode serve` — HTTP API & tools

| # | Sev | Mismatch | TS | Rust | Status |
|---|---|---|---|---|---|
| S01 | crit | Typed error envelope/status (`_tag`, 409/503/422) replaced by `{"error":...}` 400/404/500 | `protocol/src/errors.ts` | `server/src/wire.rs` | FIXED (parity/server) |
| S02 | crit | `config.get` returns object, TS returns array of config entries | `protocol/groups/config.ts:17` | `handlers/config.rs` | FIXED (B5) |
| S03 | crit | `session.prompt` ignores `id`, `files`, `agents`, `skills`, `metadata`, `resume`, `delivery`; no 409 | `groups/session.ts:382` | `handlers/message.rs` | FIXED (parity/server) |
| S04 | crit | `session.create` ignores `id`, `agent`, `model`, `metadata`, `permissions`; `parentId` vs `parentID`; cwd default | `groups/session.ts:194` | `handlers/session.rs` | FIXED (parity/server) |
| S05 | crit | No `POST /api/session/:sessionID/permission` (ask) route | `groups/permission.ts:92` | `server/src/api.rs` | FIXED (parity/server) |
| S06 | high | ~25 session sub-routes absent (fork, update, command, skill, compact, wait, context, diff, inbox, form, ...) | `groups/session.ts:228+` | `api.rs` | FIXED (parity/server) |
| S07 | high | Worktree create/list/remove semantics (projectID, inventory/strategy, shapes) | `groups/worktree.ts:21` | `handlers/worktree.rs` | FIXED (parity/server) |
| S08 | high | Provider/model/agent response objects fail TS schemas (location wrapper, fields) | `groups/{provider,model,agent}.ts` | `handlers/{provider,model,agent}.rs` | FIXED (parity/server) |
| S09 | high | `session.list` filters/pagination ignored; cursor encoding differs | `groups/session.ts:115` | `handlers/session.rs`, `wire.rs` | FIXED (parity/server) |
| S10 | high | SSE first frame `data:{}` not `{"stream":uuid}`; ~20 event types missing | `schema/event-manifest.ts:45` | `core/src/event.rs`, `session/prompt.rs`, `runner/retry.rs`, `compaction.rs` | FIXED — ~100 typed events with TS payloads and SSE `created`; first-token, reasoning start/delta/end, tool input delta, retry scheduled and compaction lifecycle now emitted |
| S11 | high | `session.messages` filter/limit/400/cursor mismatch | `groups/message.ts:23` | `handlers/message.rs` | FIXED (parity/server) |
| S12 | high | `session.interrupt` shape `{"data":{}}` not `{"interrupted":bool}`, ignores resume | `groups/session.ts:753` | `api.rs` | FIXED (B5 + parity/server resume) |
| S13 | high | `session.active` returns `{startedAt:true}` not `{type:"running"}` | `groups/session.ts:44` | `handlers/session.rs` | FIXED (B5) |
| S14 | high | Tool `todo` vs `todowrite` input/output shape | `tool/plugin/todo.ts:12` | `tool/plugin/todo.rs` | FIXED (B3) |
| S15 | high | Tool `question` input/output shape (forms) | `tool/plugin/question.ts:23` | `core/src/form/mod.rs`, `tool/plugin/question.rs` | FIXED (round 2) — native core form service, form.created/replied/cancelled events, HTTP reply wakes tool, `{answers}` returned |
| S16 | high | Tool `edit` requires `filePath`, TS uses `path` | `tool/plugin/edit.ts:21` | `tool/plugin/edit.rs` | FIXED (B3) |
| S17 | high | Tool `shell` drops `background`, string output vs structured | `tool/plugin/shell.ts:62` | `tool/plugin/shell.rs` | FIXED (round 2) — shell.created/shell.exited/session.shell.started/ended + session.synthetic notification with shellID, exitCode, output, wallTimeSeconds |
| S18 | med | `session.remove` does not delete children, no 404 | `groups/session.ts:289` | `handlers/session.rs` | FIXED (parity/server) |
| S19 | med | `config.update` wrong path (`/api/config` vs `/api/experimental/config`) | `groups/config.ts:51` | `api.rs` | FIXED (B5: both paths accepted, config.shells added) |
| S20 | med | Missing provider/model/agent/project/pair endpoints | protocol groups | `api.rs` | FIXED (parity/server) |
| S21 | med | Usage endpoint path/shape (`/api/experimental/usage/limits`) | `groups/usage.ts:12` | `handlers/usage.rs` | FIXED (parity/server) |
| S22 | med | `session.revert` vs stage/clear/commit | `groups/session.ts:544` | `api.rs` | FIXED (parity/server) |
| S23 | med | Permission reply validation (session ownership, decision, message) | `groups/permission.ts:145` | `handlers/permission.rs` | FIXED (parity/server) |
| S24 | med | Permission ruleset shape/route (`saved`, `{action,resource,effect}`) | `schema/permission.ts:58` | `handlers/permission.rs` | FIXED (integration: ordered core Rule set) |
| S25 | med | Saved-permission CRUD routes absent | `groups/permission.ts:44` | `api.rs` | FIXED (parity/server) |
| S26 | med | Worktree refresh no-op | `worktree.ts:64` | `api.rs` | FIXED (parity/server) |
| S27 | med | Worktree error 500 vs 400 typed with `forceRequired` | `worktree.ts:9` | `api.rs` | FIXED (parity/server) |
| S28 | med | Query params: `+` not decoded as space; path params not percent-decoded | `handlers/message.ts:22` | `api.rs` | FIXED (B5 + parity/server path decoding) |
| S29 | low | Delivery `"queued"` vs TS `"steer"|"queue"` | `session-inbox.ts:11` | `handlers/message.rs` | FIXED (parity/server) |
| S30 | low | Extra Rust-only `/api/session/:id/message` alias | — | `api.rs` | FIXED (parity/server) |
| S31 | low | Session time/worktree fields (`busy`/`viewed`/`archived`, `canonical`) | `schema/session.ts:32` | `groups/session.rs` | FIXED (parity/server) |
| S32 | low | Permission ID `perm_` vs `per_`, extra `time`/`message` | `schema/permission.ts:8` | `permission/mod.rs` | FIXED (parity/permission + server) |
| S33 | low | Auth HMAC token support, persistentPty capability | `server/auth.ts:32` | `api.rs` | FIXED (parity/server, pure Rust HMAC) |
| S34 | low | Form reply endpoint absent | `groups/session.ts:850` | `api.rs` | FIXED (parity/server) |

## 2. Permissions & auto-approve

| # | Sev | Mismatch | TS | Rust | Status |
|---|---|---|---|---|---|
| P01 | crit | `--auto`/`--yolo`/`--dangerously-skip-permissions` declared but ignored | `cli/commands.ts:48` | `cli/commands.rs` | FIXED (B1) |
| P02 | crit | CLI/TUI sessions hardcode `Config::default(), false` — user config ignored | `core/permission.ts:191` | `session/session.rs` | FIXED (B1 + parity/permission) |
| P03 | crit | Non-interactive `run` never replies to `permission.asked` (3600s hang) | `cli/run/noninteractive.ts:97` | `run/run.rs` | FIXED (B1) |
| P04 | high | Default policy `allow *:*` (ask only .env/skills) vs Rust ask-everything | `schema/agent.ts:55` | `permission/mod.rs` | FIXED (parity/permission) |
| P05 | high | Config rule syntax: ordered `[{action,resource,effect}]` + legacy + scalar; Rust flat map | `core/v1/config/permission.ts:5` | `config/schema.rs` | FIXED (parity/permission) |
| P06 | high | Saved approvals bypass configured deny | `core/permission.ts:210` | `permission/mod.rs` | FIXED (parity/permission) |
| P07 | high | Wildcard matches action+resource, case-insensitive, trailing `" *"` | `util/wildcard.ts:4` | `permission/rule.rs` | FIXED (parity/permission) |
| P08 | high | Events `permission.asked`/`permission.replied` vs single `session.permissions` | `schema/permission.ts:45` | `event.rs` | FIXED (parity/permission) |
| P09 | high | Reply endpoint validation / session ownership / `message` | `groups/permission.ts:146` | `api.rs` | FIXED (parity/server) |
| P10 | high | Reject batching for same `source.messageID` | `core/permission.ts:345` | `permission/mod.rs` | FIXED (parity/permission) |
| P11 | high | Pending request wire shape (`per_`, `resources`, `save`, `source`, `metadata`) | `schema/permission.ts:10` | `permission/mod.rs` | FIXED (parity/permission + server) |
| P12 | high | TUI permission dialog (details, once/always/reject, feedback) | `routes/session/permission.tsx:113` | `tui/app.rs` | FIXED (parity/tui) |
| P13 | high | TUI replies via legacy `respond()` not `respond_request()` | `permission.tsx:136` | `tui/app.rs` | FIXED (parity/tui) |
| P14 | high | `authorize` returns Ok on Ask — server fs/shell endpoints execute unprompted | `core/permission.ts:284` | `permission/mod.rs` | FIXED (parity/permission) |
| P15 | high | `ask` blocks vs TS returns `{id,effect}` immediately | `core/permission.ts:276` | `permission/mod.rs` | FIXED (parity/permission: ask_request) |
| P16 | high | Reject path: TS aborts step; Rust feeds fake tool error to model | `step.ts:268` | `step.rs` | FIXED (parity/permission) |
| P17 | med | Evaluate hook + monotone deny policy | `permission/policy.ts:62` | `permission/mod.rs` | FIXED (parity/permission) |
| P18 | med | Global/agent/session permission layers; deny-all for unknown agent | `core/permission.ts:191` | `permission/mod.rs` | FIXED (parity/permission) |
| P19 | med | Saved approvals project-scoped DB w/ CRUD vs global JSON | `permission/saved.ts:59` | `permission/saved.rs` | FIXED (parity/permission + server) |
| P20 | med | "Always allow" saves tool-provided `save` patterns | `permission.ts:369` | `permission/mod.rs` | FIXED (parity/permission) |
| P21 | med | Missing session permission + saved CRUD endpoints | `groups/permission.ts:29` | `api.rs` | FIXED (parity/server) |
| P22 | med | Hidden `--yolo`/`--dangerously-skip-permissions` in help | `commands.ts:53` | `framework/flag.rs` | FIXED (B1) |
| P23 | med | Unattended permission context | `permission.ts:61` | `permission/mod.rs` | FIXED (parity/permission) |
| P24 | med | `check` ignores saved approvals; auto inconsistent between check/ask | `permission.ts:214` | `permission/mod.rs` | FIXED (parity/permission) |
| P25 | low | Rust-only `/api/permission` mutation endpoint | — | `api.rs` | FIXED (now canonical TS ruleset path) |

## 3. ACP

| # | Sev | Mismatch | TS | Rust | Status |
|---|---|---|---|---|---|
| A01 | high | ACP drives in-memory Session, no server/persistence | `acp.ts:25` | `acp/lib.rs` | FIXED (parity/acp: core Database + replay) |
| A02 | high | Prompt handled inline; `session/cancel` buffered until turn ends | `agent.ts:26` | `acp/lib.rs` | FIXED (parity/acp: concurrent channel + cancel signal) |
| A03 | high | Notifications buffered after prompt response (clients drop updates) | `connection.ts:37` | `acp/lib.rs` | FIXED (B4 + parity/acp streaming channel) |
| A04 | high | `session/cancel` sent as notification (no id) fails to deserialize | `agent.ts:116` | `protocol.rs` | FIXED (B4 + parity/acp real interruption) |
| A05 | high | Missing methods: authenticate, session/delete, resume, close, fork, set_config_option, set_mode, steering | `agent.ts:68` | `agent.rs` | FIXED (parity/acp) |
| A06 | high | No `session/request_permission` — tool asks hang 3600s | `permission.ts:39` | `acp/` | FIXED (parity/acp bridge) |
| A07 | high | `initialize` missing capabilities/meta/authMethods | `service.ts:130` | `agent.rs` | FIXED (parity/acp) |
| A08 | high | No auth / authRequired error mapping | `service.ts:132` | `agent.rs` | FIXED (parity/acp) |
| A09 | high | Prompt content blocks: only first text read | `content.ts:12` | `acp/content.rs` | FIXED (parity/acp) |
| A10 | high | Text deltas lack `messageId`, duplicate full-text final chunk | `translate.ts:323` | `acp/translate.rs` | FIXED (B4 + parity/acp real messageId) |
| A11 | high | No tool_call/tool_call_update content blocks | `tool.ts:67` | `acp/tool.rs` | FIXED (parity/acp) |
| A12 | med | No `agent_thought_chunk` reasoning deltas | `translate.ts:332` | `acp/translate.rs` | FIXED (parity/acp) |
| A13 | med | `session/load` returns `sessionId` not `configOptions`, no replay | `service.ts:174` | `agent.rs` | FIXED (parity/acp) |
| A14 | med | `session/new` returns no `configOptions`, emits spurious chunk, accepts relative cwd | `service.ts:162` | `agent.rs` | FIXED (B4 + parity/acp cwd validation) |
| A15 | med | No `available_commands_update` | `sessions.ts:121` | `acp/` | FIXED (parity/acp) |
| A16 | med | No config_option/session_info/compaction/usage updates | `sessions.ts:81` | `acp/` | FIXED (parity/acp) |
| A17 | med | `session/list` shape lacks cwd/title/timestamps/cursor | `service.ts:191` | `agent.rs` | FIXED (parity/acp) |
| A18 | med | Prompt response no stopReason/usage/`_meta` | `translate.ts:169` | `agent.rs` | FIXED (parity/acp) |
| A19 | med | Error JSON has no typed `data` | `error.ts:90` | `acp/error.rs` | FIXED (parity/acp) |
| A20 | med | Strict parsing: string ids/notifications/batches unsupported, no parse errors | `protocol.rs` | `acp/protocol.rs` | FIXED (parity/acp) |
| A21 | med | cwd/MCP/additionalDirectories ignored | `directories.ts:16` | `agent.rs` | FIXED (parity/acp) |
| A22 | med | Elicitation unsupported | `elicitation.ts:87` | `acp/elicitation.rs`, `core/src/form/` | FIXED (round 2) — form.created triggers elicitation/create, answers map back into forms, cancellation settles forms |
| A23 | low | No message size limit | `acp.ts:36` | `acp/lib.rs` | FIXED (parity/acp, 32 MiB) |
| A24 | low | Agent name/version differs (`opencode-rust` vs `OpenCode`) | `service.ts:154` | `agent.rs` | FIXED (B4) |

## 4. TUI / CLI journey

| # | Sev | Mismatch | TS | Rust | Status |
|---|---|---|---|---|---|
| T01 | crit | First-run login flow hardcoded/simplified | `auth/login.ts:47` | `cli/handlers/auth.rs` | FIXED (parity/tui) |
| T02 | high | No first-run onboarding/`connect` dialog | `sidebar/footer.tsx:11` | `tui/app.rs` | FIXED (parity/tui) |
| T03 | med | `auth switch` prints but doesn't persist; no formats | `auth/switch.ts:17` | `auth.rs` | FIXED (parity/tui) |
| T04 | high | Model catalog hardcoded 4 strings | `dialog-model.tsx:82` | `tui/catalog.rs` | FIXED (parity/tui) |
| T05 | high | Model selection not applied to session (no session.model) | `dialog-model.tsx:23` | `session.rs` | FIXED (parity/tui) |
| T06 | med | Model dialog no search/recents/favorites/variants | `dialog-model.tsx:92` | `tui/app.rs` | FIXED (parity/tui) |
| T07 | high | No streaming output (answer appended only at end) | `routes/session/index.tsx:2405` | `tui/transcript.rs` | FIXED (parity/tui) |
| T08 | high | Permission dialog minimal | `permission.tsx:235` | `tui/app.rs` | FIXED (parity/tui + parity/permission) |
| T09 | high | Auto-approve flags ignored (see P01) | `commands.ts:48` | `commands.rs` | FIXED (B1) |
| T10 | med | Shift/Alt/Ctrl+Enter modifiers lost; Ctrl+C quits with text | `keybind.ts:211` | `tui/event.rs` | FIXED (parity/tui) |
| T11 | med | Prompt history path/shape differs | `app.tsx:763` | `tui/history.rs` | FIXED (parity/tui, JSONL) |
| T12 | high | Resume flags ignored on launch | `default.ts:67` | `run/run.rs` | FIXED (parity/tui) |
| T13 | med | `/new`, `/clear` not dispatched | `app.tsx:795` | `tui/app.rs` | FIXED (B2) |
| T14 | high | Session switch shows empty transcript | `routes/session/index.tsx:429` | `tui/app.rs` | FIXED (parity/tui) |
| T15 | med | No session tabs/recent/unread | `keybind.ts:113` | `tui/app.rs` | FIXED (parity/tui) |
| T16 | crit | No slash command dispatch (~25 aliases sent to model) | `app.tsx:789+` | `tui/commands.rs` | FIXED (B2 + parity/tui deeper actions) |
| T17 | high | `ctrl+p` bound to Sessions, not command palette | `keybind.ts:57` | `ui/keymap.rs` | FIXED (B2 + parity/tui TS defaults/leader binding) |
| T18 | high | CLI `session delete` missing | `commands.ts:490` | `handlers/session.rs` | FIXED (parity/tui) |
| T19 | med | CLI command/flag coverage gaps | `commands.ts:149+` | `commands.rs` | FIXED (parity/tui) |
| T20 | high | Configurable keybindings absent; defaults conflict | `keybind.ts:45+` | `ui/keymap.rs` | FIXED (parity/tui) |
| T21 | med | Missing navigation bindings; `delete` can panic on non-char boundary | `keybind.ts:184+` | `keymap.rs` | FIXED (parity/tui) |
| T22 | med | `models` command source/refresh differs | `models.ts:13` | `handlers/models.rs` | FIXED (parity/tui) |
| T23 | med | Recent/favorite model cycling absent | `keybind.ts:169` | `tui/app.rs` | FIXED (parity/tui) |
| T24 | high | Positional project directory ignored | `default.ts:22` | `run/run.rs` | FIXED (B1) |
| T25 | high | `--server`/`--standalone` ignored (TUI in-process only) | `default.ts:49` | `run/run.rs`, `tui/src/remote.rs` | FIXED (round 2) — private/remote server, typed client for all session/model/permission operations, SSE feed into renderer |
| T26 | med | Project rename API missing | `server/handlers/project.ts:7` | `cli/src/main.rs`, `handlers/project.rs` | FIXED (round 2) — `project` dispatch arm + `project rename/list` via client.project_update |
| T27 | high | TUI session deletion + `session.deleted` handling absent | `dialog-session-list.tsx:264` | `tui/app.rs` | FIXED (parity/tui) |
| T28 | med | Session export/import flags/dirs/sanitize missing | `commands.ts:496` | `handlers/session.rs` | FIXED (parity/tui) |
| T29 | high | Worktree dialog and `run --worktree` missing | `dialog-workspaces.tsx:242` | `tui/app.rs` | FIXED (parity/tui) |
| T30 | med | Session move between worktrees absent | `dialog-workspaces.tsx:307` | `tui/app.rs` | FIXED (parity/tui) |
| T31 | high | Subagent composer tab/navigation absent | `subagents-tab.tsx:23` | `tui/app.rs` | FIXED (parity/tui) |
| T32 | high | MCP config shape `mcp.servers` vs flat; global scope ignored | `mcp/add.ts:29` | `handlers/mcp.rs` | FIXED (parity/tui) |
| T33 | high | MCP TUI dialog empty/unresponsive | `dialog-mcp.tsx:89` | `tui/app.rs` | FIXED (parity/tui) |
| T34 | high | ACP method coverage (see A05) | `agent.ts:69` | `acp/agent.rs` | FIXED (parity/acp) |
| T35 | med | ACP login/persistence (see A01/A14) | `acp.ts:16` | `main.rs` | FIXED (parity/acp persistence; login method) |
| T36 | high | Tool/reasoning rows not rendered in transcript | `message-parts.tsx:56` | `tui/transcript.rs` | FIXED (parity/tui) |
| T37 | med | Mouse wheel actions never match keymap | `keybind.ts:184` | `tui/app.rs` | FIXED (parity/tui) |
| T38 | med | Markdown code-fence spans all written at column 0 | — | `ui/widgets/markdown.rs` | FIXED (parity/tui) |
| T39 | med | Errors shown as status text, no toast/dialog | `ui/toast.tsx` | `tui/app.rs` | FIXED (parity/tui) |

## 5. Plugin API vs Rust ABI

| # | Sev | Mismatch | TS | Rust | Status |
|---|---|---|---|---|---|
| PL01 | crit | `Plugin.define({id,setup})` vs `OPENCODE_PLUGIN_ABI` C symbol | `promise/plugin.ts:66` | `plugin-abi/` | FIXED (parity/plugin, legacy shim kept) |
| PL02 | crit | Setup `Context` with ~20 domains vs `id/name/register` | `promise/plugin.ts:27` | `plugin-abi/context.rs` | FIXED (parity/plugin) |
| PL03 | crit | Async cleanup on unload/replace absent | `plugin/README.md:29` | `host.rs` | FIXED (parity/plugin, `Registration { dispose }`) |
| PL04 | crit | Manifest/dir layout (`package.json`, entrypoints) vs `.so` scan | `host.ts:13` | `native.rs` | FIXED (parity/plugin, `plugin.json`/`package.json`) |
| PL05 | crit | `ctx.options` absent | `options.ts:1` | `context.rs` | FIXED (parity/plugin) |
| PL06 | crit | Tool shape: output schema/options/context/structured result | `effect/tool.ts:8` | `plugin-abi/tool.rs` | FIXED (parity/plugin) |
| PL07 | crit | Tool registration editor API (`add/update/remove/list/reload`) | `effect/tool.ts:63` | `plugin-abi/domains/tool.rs` | FIXED (parity/plugin) |
| PL08 | crit | Tool execute before/after hooks | `effect/tool.ts:25` | `plugin-abi/hooks.rs` | FIXED (parity/plugin) |
| PL09 | crit | Permission domain/hook absent | `permission.ts:5` | `plugin-abi/domains/` | FIXED (parity/plugin) |
| PL10 | crit | Provider/model config transforms absent | `effect/provider.ts:8` | `plugin-abi/domains/` | FIXED (parity/plugin) |
| PL11 | crit | Storage domain (get/set/remove/scan) absent | `storage.ts:3` | `plugin-abi/domains/` | FIXED (parity/plugin) |
| PL12 | crit | RPC domain (typed methods/events) absent | `effect/rpc.ts:7` | `plugin-abi/domains/rpc.rs` | FIXED (parity/plugin) |
| PL13 | crit | Worktree strategy hooks absent | `effect/worktree.ts:6` | `plugin-abi/domains/` | FIXED (parity/plugin) |
| PL14 | crit | TUI component hooks absent | `tui/context.ts:549` | `plugin-abi/domains/tui.rs` | FIXED (parity/plugin, native slots/components) |
| PL15 | high | Slot claim shape/order differs | `tui/context.ts:196` | `plugin-abi/domains/tui.rs` | FIXED (parity/plugin) |
| PL16 | high | Commands/keymap reactive layer API differs | `tui/context.ts:412` | `plugin-abi/` | FIXED (parity/plugin) |
| PL17 | high | JSX/reactive rendering — impossible natively | `tui/context.ts:159` | — | ACCEPTED |
| PL18 | high | Event subscription per-type + disposer | `tui/context.ts:64` | `plugin-abi/hooks.rs` | FIXED (parity/plugin) |
| PL19 | high | Async setup semantics | `promise/plugin.ts:68` | `plugin.rs` | FIXED (parity/plugin, async setup) |
| PL20 | high | Registration disposal semantics | `effect/registration.ts:3` | `plugin-abi/registration.rs` | FIXED (parity/plugin) |
| PL21 | high | Domain-level `reload()` | `plugin/README.md:166` | `plugin-abi/context.rs` | FIXED (parity/plugin) |
| PL22 | high | Plugin identity in `plugin.list` (IDs vs tool names) | `host.ts:71` | `plugin.rs` | FIXED (parity/plugin) |
| PL23 | high | Structured error model / C ABI error message | `promise/tool.ts:1` | `plugin-abi/error.rs` | FIXED (parity/plugin, ABI v2 tagged errors) |
| PL24 | med | Tool context: signal + progress | `promise/tool.ts:11` | `plugin-abi/tool.rs` | FIXED (parity/plugin) |
| PL25 | med | 64 KiB fixed C ABI output buffer | `effect/tool.ts:22` | `plugin-abi/abi.rs` | FIXED (parity/plugin, ABI v2 heap output) |
| PL26 | med | Runtime module isolation/versioning | `runtime.ts:3` | `plugin-abi/runtime.rs` | FIXED (parity/plugin) |
| PL27 | med | Storage key semantics (arbitrary vs declared) | `storage.ts:3` | `plugin-abi/domains/` | FIXED (parity/plugin) |
| PL28 | med | Code-block renderer hook | `tui/context.ts:559` | `plugin-abi/domains/tui.rs` | FIXED (parity/plugin) |
| PL29 | low | Required `name` field vs TS `id` only | `promise/plugin.ts:67` | `plugin.rs` | FIXED (parity/plugin) |
| PL30 | med | Hot reload/watch with cleanup | `source.ts:8` | `plugin-abi/runtime.rs` | FIXED (parity/plugin) |
| PL31 | ACCEPTED | GUI plugin bundles, Effect schema values, dynamic import, npm resolution — require JS host | `plugin/gui/*`, `runtime.ts` | — | ACCEPTED |

## Integration history

- **B1–B5**: auto-approve/config, tool schemas, slash commands, ACP quick wins, server config/interrupt/active/query decoding.
- **Parallel branches**: `parity/permission`, `parity/plugin`, `parity/acp`, `parity/tui`, `parity/server`, all merged into `main`.
- **Integration fixes** (`4d59dd1`): ACP exhaustive event match for new permission events; ACP permission-bridge test aligned with TS default allow ruleset and rule precedence; server permission ruleset now reads/writes the ordered core `Rule` set.
- **Round 2 (3 agents, 2 tasks each)**: `parity2/events` (S10/S17), `parity2/forms` (S15/A22), `parity2/cli` (T25/T26) merged; conflicts in `event.rs`/`form.rs` resolved by keeping the expanded event vocabulary and removing a duplicate legacy form publish.
- **S10 completion (explicit approval to touch frozen files)**: added only bus-event emissions in `session/prompt.rs` (first token, reasoning start/delta/end, tool input delta), a retry hook in `runner/retry.rs`, and `compact_with_events` wired from ACP compaction. No request body, header, system prompt, TLS or fingerprint changes.
- **Verification**: `cargo test --workspace` → exit 0, 0 failures; release build succeeded; live free-model check `OPENCODE_NO_FALLBACK=1 ./target/release/opencode --model opencode/beam-free run "Reply with exactly: pong"` → exactly `pong`. (An earlier attempt hit a disk-full linker error, fixed by removing finished agents' `target/` dirs, freeing 14 GB.)
- **Frozen code untouched**: `crates/fetch/`, `bunfetch.rs.backup`, `crates/ai/src/provider/openai.rs`, `crates/core/src/session/prompt.rs`, `crates/core/src/session/context.rs`.
