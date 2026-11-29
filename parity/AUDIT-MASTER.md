# Drop-in parity audit — TS `anomalyco/opencode` vs `opencode-rs`

Reference TS clone: `/home/ubuntu/opencode-ts` (v2.4.1, branch `dev`).
Rust port: `/home/ubuntu/opencode-rs`.
Frozen (do not touch): `crates/fetch/`, `bunfetch.rs.backup`, TLS/fingerprint code.

Status legend: `OPEN` / `FIXED` / `PARTIAL` / `ACCEPTED` (impossible without JS host).

## 1. `opencode serve` — HTTP API & tools

| # | Sev | Mismatch | TS | Rust | Status |
|---|---|---|---|---|---|
| S01 | crit | Typed error envelope/status (`_tag`, 409/503/422) replaced by `{"error":...}` 400/404/500 | `protocol/src/errors.ts` | `server/src/wire.rs:137` | OPEN |
| S02 | crit | `config.get` returns object, TS returns array of config entries | `protocol/groups/config.ts:17` | `handlers/config.rs:5` | FIXED (B5) |
| S03 | crit | `session.prompt` ignores `id`, `files`, `agents`, `skills`, `metadata`, `resume`, `delivery`; no 409 | `groups/session.ts:382` | `handlers/message.rs:64` | OPEN |
| S04 | crit | `session.create` ignores `id`, `agent`, `model`, `metadata`, `permissions`; `parentId` vs `parentID`; cwd default | `groups/session.ts:194` | `handlers/session.rs:33` | OPEN |
| S05 | crit | No `POST /api/session/:sessionID/permission` (ask) route | `groups/permission.ts:92` | `server/src/api.rs:353` | OPEN |
| S06 | high | ~25 session sub-routes absent (fork, update, command, skill, compact, wait, context, diff, inbox, form, ...) | `groups/session.ts:228+` | `api.rs:568+` | OPEN |
| S07 | high | Worktree create/list/remove semantics (projectID, inventory/strategy, shapes) | `groups/worktree.ts:21` | `handlers/worktree.rs:16` | OPEN |
| S08 | high | Provider/model/agent response objects fail TS schemas (location wrapper, fields) | `groups/{provider,model,agent}.ts` | `handlers/{provider,model,agent}.rs` | OPEN |
| S09 | high | `session.list` filters/pagination ignored; cursor encoding differs | `groups/session.ts:115` | `handlers/session.rs:10`, `wire.rs:21` | OPEN |
| S10 | high | SSE first frame `data:{}` not `{"stream":uuid}`; ~20 event types missing | `schema/event-manifest.ts:45` | `core/src/event.rs:10` | OPEN |
| S11 | high | `session.messages` filter/limit/400/cursor mismatch | `groups/message.ts:23` | `handlers/message.rs:8` | OPEN |
| S12 | high | `session.interrupt` shape `{"data":{}}` not `{"interrupted":bool}`, ignores resume | `groups/session.ts:753` | `api.rs:601` | PARTIAL (B5: unwrapped interrupted:true; resume flag still ignored) |
| S13 | high | `session.active` returns `{startedAt:true}` not `{type:"running"}` | `groups/session.ts:44` | `handlers/session.rs:161` | FIXED (B5) |
| S14 | high | Tool `todo` vs `todowrite` input/output shape | `tool/plugin/todo.ts:12` | `tool/plugin/todo.rs:12` | FIXED (B3) |
| S15 | high | Tool `question` input/output shape (forms) | `tool/plugin/question.ts:23` | `tool/plugin/question.rs:13` | PARTIAL (B3: shapes match; native form UI still absent) |
| S16 | high | Tool `edit` requires `filePath`, TS uses `path` | `tool/plugin/edit.ts:21` | `tool/plugin/edit.rs:13` | FIXED (B3) |
| S17 | high | Tool `shell` drops `background`, string output vs structured | `tool/plugin/shell.ts:62` | `tool/plugin/shell.rs:38` | PARTIAL (B3: background + structured output; completion notification still absent) |
| S18 | med | `session.remove` does not delete children, no 404 | `groups/session.ts:289` | `handlers/session.rs:109` | OPEN |
| S19 | med | `config.update` wrong path (`/api/config` vs `/api/experimental/config`) | `groups/config.ts:51` | `api.rs:330` | FIXED (B5: both paths accepted, config.shells added) |
| S20 | med | Missing provider/model/agent/project/pair endpoints | protocol groups | `api.rs:316+` | OPEN |
| S21 | med | Usage endpoint path/shape (`/api/experimental/usage/limits`) | `groups/usage.ts:12` | `handlers/usage.rs:7` | OPEN |
| S22 | med | `session.revert` vs stage/clear/commit | `groups/session.ts:544` | `api.rs:589` | OPEN |
| S23 | med | Permission reply validation (session ownership, decision, message) | `groups/permission.ts:145` | `handlers/permission.rs:25` | OPEN |
| S24 | med | Permission ruleset shape/route (`saved`, `{action,resource,effect}`) | `schema/permission.ts:58` | `handlers/permission.rs:43` | OPEN |
| S25 | med | Saved-permission CRUD routes absent | `groups/permission.ts:44` | `api.rs:353` | OPEN |
| S26 | med | Worktree refresh no-op | `worktree.ts:64` | `api.rs:431` | OPEN |
| S27 | med | Worktree error 500 vs 400 typed with `forceRequired` | `worktree.ts:9` | `api.rs:409` | OPEN |
| S28 | med | Query params: `+` not decoded as space; path params not percent-decoded | `handlers/message.ts:22` | `api.rs:289` | PARTIAL (B5: `+` decoded; path params still escaped) |
| S29 | low | Delivery `"queued"` vs TS `"steer"|"queue"` | `session-inbox.ts:11` | `handlers/message.rs:93` | OPEN |
| S30 | low | Extra Rust-only `/api/session/:id/message` alias | — | `api.rs:620` | OPEN |
| S31 | low | Session time/worktree fields (`busy`/`viewed`/`archived`, `canonical`) | `schema/session.ts:32` | `groups/session.rs:22` | OPEN |
| S32 | low | Permission ID `perm_` vs `per_`, extra `time`/`message` | `schema/permission.ts:8` | `permission/mod.rs:35` | OPEN |
| S33 | low | Auth HMAC token support, persistentPty capability | `server/auth.ts:32` | `api.rs:154` | OPEN |
| S34 | low | Form reply endpoint absent | `groups/session.ts:850` | `api.rs` | OPEN |

## 2. Permissions & auto-approve

| # | Sev | Mismatch | TS | Rust | Status |
|---|---|---|---|---|---|
| P01 | crit | `--auto`/`--yolo`/`--dangerously-skip-permissions` declared but ignored | `cli/commands.ts:48` | `cli/commands.rs:12`, `run/run.rs:79` | FIXED (B1) |
| P02 | crit | CLI/TUI sessions hardcode `Config::default(), false` — user config ignored | `core/permission.ts:191` | `session/session.rs:26` | PARTIAL (B1: config+auto passed; rule syntax flat — P05) |
| P03 | crit | Non-interactive `run` never replies to `permission.asked` (3600s hang) | `cli/run/noninteractive.ts:97` | `permission/mod.rs:212`, `run/run.rs:175` | FIXED (B1) |
| P04 | high | Default policy `allow *:*` (ask only .env/skills) vs Rust ask-everything | `schema/agent.ts:55` | `permission/mod.rs:112` | OPEN |
| P05 | high | Config rule syntax: ordered `[{action,resource,effect}]` + legacy + scalar; Rust flat map | `core/v1/config/permission.ts:5` | `config/schema.rs:20` | OPEN |
| P06 | high | Saved approvals bypass configured deny | `core/permission.ts:210` | `permission/mod.rs:158` | OPEN |
| P07 | high | Wildcard matches action+resource, case-insensitive, trailing `" *"` | `util/wildcard.ts:4` | `permission/rule.rs:4` | OPEN |
| P08 | high | Events `permission.asked`/`permission.replied` vs single `session.permissions` | `schema/permission.ts:45` | `event.rs:11` | OPEN |
| P09 | high | Reply endpoint validation / session ownership / `message` | `groups/permission.ts:146` | `api.rs:356` | OPEN |
| P10 | high | Reject batching for same `source.messageID` | `core/permission.ts:345` | `permission/mod.rs:269` | OPEN |
| P11 | high | Pending request wire shape (`per_`, `resources`, `save`, `source`, `metadata`) | `schema/permission.ts:10` | `permission/mod.rs:35` | OPEN |
| P12 | high | TUI permission dialog (details, once/always/reject, feedback) | `routes/session/permission.tsx:113` | `tui/app.rs:186` | OPEN |
| P13 | high | TUI replies via legacy `respond()` not `respond_request()` | `permission.tsx:136` | `tui/app.rs:237` | OPEN |
| P14 | high | `authorize` returns Ok on Ask — server fs/shell endpoints execute unprompted | `core/permission.ts:284` | `permission/mod.rs:176` | OPEN |
| P15 | high | `ask` blocks vs TS returns `{id,effect}` immediately | `core/permission.ts:276` | `permission/mod.rs:198` | OPEN |
| P16 | high | Reject path: TS aborts step; Rust feeds fake tool error to model | `step.ts:268` | `step.rs:73` | OPEN |
| P17 | med | Evaluate hook + monotone deny policy | `permission/policy.ts:62` | — | OPEN |
| P18 | med | Global/agent/session permission layers; deny-all for unknown agent | `core/permission.ts:191` | `permission/mod.rs:87` | OPEN |
| P19 | med | Saved approvals project-scoped DB w/ CRUD vs global JSON | `permission/saved.ts:59` | `permission/mod.rs:127` | OPEN |
| P20 | med | "Always allow" saves tool-provided `save` patterns | `permission.ts:369` | `permission/mod.rs:294` | OPEN |
| P21 | med | Missing session permission + saved CRUD endpoints | `groups/permission.ts:29` | `api.rs:353` | OPEN |
| P22 | med | Hidden `--yolo`/`--dangerously-skip-permissions` in help | `commands.ts:53` | `framework/flag.rs:3` | FIXED (B1) |
| P23 | med | Unattended permission context | `permission.ts:61` | boolean `auto` only | OPEN |
| P24 | med | `check` ignores saved approvals; auto inconsistent between check/ask | `permission.ts:214` | `permission/mod.rs:113` | OPEN |
| P25 | low | Rust-only `/api/permission` mutation endpoint | — | `api.rs:367` | OPEN |

## 3. ACP

| # | Sev | Mismatch | TS | Rust | Status |
|---|---|---|---|---|---|
| A01 | high | ACP drives in-memory Session, no server/persistence | `acp.ts:25` | `acp/lib.rs:13` | OPEN |
| A02 | high | Prompt handled inline; `session/cancel` buffered until turn ends | `agent.ts:26` | `acp/lib.rs:20` | OPEN |
| A03 | high | Notifications buffered after prompt response (clients drop updates) | `connection.ts:37` | `acp/lib.rs:26` | PARTIAL (B4: updates now written before response; still batched, not streamed live) |
| A04 | high | `session/cancel` sent as notification (no id) fails to deserialize | `agent.ts:116` | `protocol.rs:7` | PARTIAL (B4: id-less notifications parsed and cancel recorded; no real in-flight interruption) |
| A05 | high | Missing methods: authenticate, session/delete, resume, close, fork, set_config_option, set_mode, steering | `agent.ts:68` | `agent.rs:129` | OPEN |
| A06 | high | No `session/request_permission` — tool asks hang 3600s | `permission.ts:39` | — | OPEN |
| A07 | high | `initialize` missing capabilities/meta/authMethods | `service.ts:130` | `agent.rs:40` | OPEN |
| A08 | high | No auth / authRequired error mapping | `service.ts:132` | `agent.rs:40` | OPEN |
| A09 | high | Prompt content blocks: only first text read | `content.ts:12` | `agent.rs:76` | OPEN |
| A10 | high | Text deltas lack `messageId`, duplicate full-text final chunk | `translate.ts:323` | `agent.rs:94` | PARTIAL (B4: messageId added, duplicate removed; id is synthetic) |
| A11 | high | No tool_call/tool_call_update content blocks | `tool.ts:67` | — | OPEN |
| A12 | med | No `agent_thought_chunk` reasoning deltas | `translate.ts:332` | `session/prompt.rs:122` | OPEN |
| A13 | med | `session/load` returns `sessionId` not `configOptions`, no replay | `service.ts:174` | `agent.rs:56` | OPEN |
| A14 | med | `session/new` returns no `configOptions`, emits spurious chunk, accepts relative cwd | `service.ts:162` | `agent.rs:45` | PARTIAL (B4: configOptions + no spurious chunk; cwd validation still open) |
| A15 | med | No `available_commands_update` | `sessions.ts:121` | — | OPEN |
| A16 | med | No config_option/session_info/compaction/usage updates | `sessions.ts:81` | — | OPEN |
| A17 | med | `session/list` shape lacks cwd/title/timestamps/cursor | `service.ts:191` | `agent.rs:69` | OPEN |
| A18 | med | Prompt response no stopReason/usage/`_meta` | `translate.ts:169` | `agent.rs:116` | OPEN |
| A19 | med | Error JSON has no typed `data` | `error.ts:90` | `agent.rs:61` | OPEN |
| A20 | med | Strict parsing: string ids/notifications/batches unsupported, no parse errors | `protocol.rs:7` | `protocol.rs:7` | OPEN |
| A21 | med | cwd/MCP/additionalDirectories ignored | `directories.ts:16` | `agent.rs:46` | OPEN |
| A22 | med | Elicitation unsupported | `elicitation.ts:87` | — | OPEN |
| A23 | low | No message size limit | `acp.ts:36` | `lib.rs:20` | OPEN |
| A24 | low | Agent name/version differs (`opencode-rust` vs `OpenCode`) | `service.ts:154` | `agent.rs:42` | FIXED (B4) |

## 4. TUI / CLI journey

| # | Sev | Mismatch | TS | Rust | Status |
|---|---|---|---|---|---|
| T01 | crit | First-run login flow hardcoded/simplified | `auth/login.ts:47` | `cli/handlers/auth.rs:13` | OPEN |
| T02 | high | No first-run onboarding/`connect` dialog | `sidebar/footer.tsx:11` | `tui/app.rs:74` | OPEN |
| T03 | med | `auth switch` prints but doesn't persist; no formats | `auth/switch.ts:17` | `auth.rs:31` | OPEN |
| T04 | high | Model catalog hardcoded 4 strings | `dialog-model.tsx:82` | `tui/app.rs:113` | OPEN |
| T05 | high | Model selection not applied to session (no session.model) | `dialog-model.tsx:23` | `session.rs:20` | OPEN |
| T06 | med | Model dialog no search/recents/favorites/variants | `dialog-model.tsx:92` | `tui/app.rs:448` | OPEN |
| T07 | high | No streaming output (answer appended only at end) | `routes/session/index.tsx:2405` | `tui/app.rs:135` | OPEN |
| T08 | high | Permission dialog minimal | `permission.tsx:235` | `tui/app.rs:263` | OPEN |
| T09 | high | Auto-approve flags ignored (see P01) | `commands.ts:48` | `commands.rs:12` | FIXED (B1) |
| T10 | med | Shift/Alt/Ctrl+Enter modifiers lost; Ctrl+C quits with text | `keybind.ts:211` | `tui/event.rs:39` | OPEN |
| T11 | med | Prompt history path/shape differs | `app.tsx:763` | `tui/history.rs:17` | OPEN |
| T12 | high | Resume flags ignored on launch | `default.ts:67` | `run/run.rs:79` | OPEN |
| T13 | med | `/new`, `/clear` not dispatched | `app.tsx:795` | `tui/app.rs:232` | FIXED (B2) |
| T14 | high | Session switch shows empty transcript | `routes/session/index.tsx:429` | `tui/app.rs:245` | OPEN |
| T15 | med | No session tabs/recent/unread | `keybind.ts:113` | `tui/app.rs:19` | OPEN |
| T16 | crit | No slash command dispatch (~25 aliases sent to model) | `app.tsx:789+` | `tui/app.rs:135` | PARTIAL (B2: all TS names/aliases resolved and dispatched; 10 deeper actions not yet implemented) |
| T17 | high | `ctrl+p` bound to Sessions, not command palette | `keybind.ts:57` | `ui/keymap.rs:59` | PARTIAL (B2: ctrl+p now palette; sessions on ctrl+b, not TS leader binding) |
| T18 | high | CLI `session delete` missing | `commands.ts:490` | `handlers/session.rs:6` | OPEN |
| T19 | med | CLI command/flag coverage gaps | `commands.ts:149+` | `commands.rs:28` | OPEN |
| T20 | high | Configurable keybindings absent; defaults conflict | `keybind.ts:45+` | `ui/keymap.rs:43` | OPEN |
| T21 | med | Missing navigation bindings; `delete` can panic on non-char boundary | `keybind.ts:184+` | `keymap.rs:46` | OPEN |
| T22 | med | `models` command source/refresh differs | `models.ts:13` | `handlers/models.rs:18` | OPEN |
| T23 | med | Recent/favorite model cycling absent | `keybind.ts:169` | `tui/app.rs:324` | OPEN |
| T24 | high | Positional project directory ignored | `default.ts:22` | `run/run.rs:26` | FIXED (B1) |
| T25 | high | `--server`/`--standalone` ignored (TUI in-process only) | `default.ts:49` | `run/run.rs:79` | OPEN |
| T26 | med | Project rename API missing | `server/handlers/project.ts:7` | `handlers/project.rs:6` | OPEN |
| T27 | high | TUI session deletion + `session.deleted` handling absent | `dialog-session-list.tsx:264` | `tui/app.rs:232` | OPEN |
| T28 | med | Session export/import flags/dirs/sanitize missing | `commands.ts:496` | `handlers/session.rs:19` | OPEN |
| T29 | high | Worktree dialog and `run --worktree` missing | `dialog-workspaces.tsx:242` | `tui/app.rs:19` | OPEN |
| T30 | med | Session move between worktrees absent | `dialog-workspaces.tsx:307` | `tui/app.rs:245` | OPEN |
| T31 | high | Subagent composer tab/navigation absent | `subagents-tab.tsx:23` | `tui/app.rs:19` | OPEN |
| T32 | high | MCP config shape `mcp.servers` vs flat; global scope ignored | `mcp/add.ts:29` | `handlers/mcp.rs:27` | OPEN |
| T33 | high | MCP TUI dialog empty/unresponsive | `dialog-mcp.tsx:89` | `tui/app.rs:29` | OPEN |
| T34 | high | ACP method coverage (see A05) | `agent.ts:69` | `agent.rs:39` | OPEN |
| T35 | med | ACP login/persistence (see A01/A14) | `acp.ts:16` | `main.rs:38` | OPEN |
| T36 | high | Tool/reasoning rows not rendered in transcript | `message-parts.tsx:56` | `tui/app.rs:169` | OPEN |
| T37 | med | Mouse wheel actions never match keymap | `keybind.ts:184` | `tui/app.rs:210` | OPEN |
| T38 | med | Markdown code-fence spans all written at column 0 | — | `ui/widgets/markdown.rs:20` | OPEN |
| T39 | med | Errors shown as status text, no toast/dialog | `ui/toast.tsx` | `tui/app.rs:179` | OPEN |

## 5. Plugin API vs Rust ABI

| # | Sev | Mismatch | TS | Rust | Status |
|---|---|---|---|---|---|
| PL01 | crit | `Plugin.define({id,setup})` vs `OPENCODE_PLUGIN_ABI` C symbol | `promise/plugin.ts:66` | `plugin-abi/abi.rs:6` | OPEN |
| PL02 | crit | Setup `Context` with ~20 domains vs `id/name/register` | `promise/plugin.ts:27` | `plugin-abi/plugin.rs:5` | OPEN |
| PL03 | crit | Async cleanup on unload/replace absent | `plugin/README.md:29` | `host.rs:18` | OPEN |
| PL04 | crit | Manifest/dir layout (`package.json`, entrypoints) vs `.so` scan | `host.ts:13` | `native.rs:102` | OPEN |
| PL05 | crit | `ctx.options` absent | `options.ts:1` | — | OPEN |
| PL06 | crit | Tool shape: output schema/options/context/structured result | `effect/tool.ts:8` | `plugin-abi/tool.rs:17` | OPEN |
| PL07 | crit | Tool registration editor API (`add/update/remove/list/reload`) | `effect/tool.ts:63` | `tool.rs:30` | OPEN |
| PL08 | crit | Tool execute before/after hooks | `effect/tool.ts:25` | — | OPEN |
| PL09 | crit | Permission domain/hook absent | `permission.ts:5` | — | OPEN |
| PL10 | crit | Provider/model config transforms absent | `effect/provider.ts:8` | — | OPEN |
| PL11 | crit | Storage domain (get/set/remove/scan) absent | `storage.ts:3` | — | OPEN |
| PL12 | crit | RPC domain (typed methods/events) absent | `effect/rpc.ts:7` | `handlers/rpc.rs:1` | OPEN |
| PL13 | crit | Worktree strategy hooks absent | `effect/worktree.ts:6` | `handlers/worktree.rs:42` | OPEN |
| PL14 | crit | TUI component hooks absent | `tui/context.ts:549` | — | OPEN |
| PL15 | high | Slot claim shape/order differs | `tui/context.ts:196` | upstream `lib.rs:3692` | OPEN |
| PL16 | high | Commands/keymap reactive layer API differs | `tui/context.ts:412` | upstream `lib.rs:3648` | OPEN |
| PL17 | high | JSX/reactive rendering — impossible natively | `tui/context.ts:159` | — | ACCEPTED |
| PL18 | high | Event subscription per-type + disposer | `tui/context.ts:64` | upstream `lib.rs:3661` | OPEN |
| PL19 | high | Async setup semantics | `promise/plugin.ts:68` | `plugin.rs:5` | OPEN |
| PL20 | high | Registration disposal semantics | `effect/registration.ts:3` | upstream `lib.rs:3632` | OPEN |
| PL21 | high | Domain-level `reload()` | `plugin/README.md:166` | — | OPEN |
| PL22 | high | Plugin identity in `plugin.list` (IDs vs tool names) | `host.ts:71` | `handlers/plugin.rs:5` | OPEN |
| PL23 | high | Structured error model / C ABI error message | `promise/tool.ts:1` | `tool.rs:9` | OPEN |
| PL24 | med | Tool context: signal + progress | `promise/tool.ts:11` | `tool.rs:22` | OPEN |
| PL25 | med | 64 KiB fixed C ABI output buffer | `effect/tool.ts:22` | `native.rs:48` | OPEN |
| PL26 | med | Runtime module isolation/versioning | `runtime.ts:3` | `abi.rs:6` | OPEN |
| PL27 | med | Storage key semantics (arbitrary vs declared) | `storage.ts:3` | upstream docs | OPEN |
| PL28 | med | Code-block renderer hook | `tui/context.ts:559` | `builtin/latex.rs:9` | OPEN |
| PL29 | low | Required `name` field vs TS `id` only | `promise/plugin.ts:67` | `plugin.rs:7` | OPEN |
| PL30 | med | Hot reload/watch with cleanup | `source.ts:8` | `native.rs:102` | OPEN |
| PL31 | ACCEPTED | GUI plugin bundles, Effect schema values, dynamic import, npm resolution — require JS host | `plugin/gui/*`, `runtime.ts` | — | ACCEPTED |

## Fix batches (execute in order, run `cargo test --workspace` after each)

- **B1** P01/P02/P03/T09 — thread auto-approve + loaded config through CLI/TUI/run; non-interactive responder.
- **B2** T16/T13/T17 — slash-command registry and keybinding defaults.
- **B3** S14/S15/S16/S17 — tool input/output schema aliases.
- **B4** A03/A04/A10/A24 — ACP notification ordering, cancel notification, messageId, identity.
- **B5** S01/S02/S12/S13/S28 — server error envelope + high-value endpoint shapes.
- **B6** P08/P11/S10 — permission event vocabulary and pending shape, SSE server.connected.
- **B7** PL01–PL14 structural ABI domains (as far as native ABI permits).
- Remaining deep TUI/ACP/server items tracked above; each requires its own batch.
