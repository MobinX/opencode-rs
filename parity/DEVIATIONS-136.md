# Parity register — all 136 upstream deviations

These are the 136 documented differences between the upstream Rust client and TypeScript opencode. Each is classified for this fresh Rust port. "Not applicable" means the cause (a JS host, Luau VM, or upstream-client-only quirk) does not exist here.

| # | Deviation | Status |
|---|---|---|
| 1 | `A01-decode-error-position` — A01: decode errors name a position, not a field path | aligned (implemented in this Rust port) |
| 2 | `A01-lone-surrogate-escapes` — A01: lone surrogate escapes in server JSON | aligned (implemented in this Rust port) |
| 3 | `A09-bounded-queue` — A09: bounded event batch queue | aligned (implemented in this Rust port) |
| 4 | `A09-stall-grace` — A09: one second of grace before a stalled event stream drops | aligned (implemented in this Rust port) |
| 5 | `A10-ascii-hosts` — A10: URL hosts must be ASCII | aligned (implemented in this Rust port) |
| 6 | `A10-tls-system-roots` — A10: TLS trusts the system root store | aligned (implemented in this Rust port) |
| 7 | `C01-directory-error` — C01: the error for a root directory that cannot be entered | aligned (implemented in this Rust port) |
| 8 | `C09-db-channel` — C09: the database name in `debug paths` | aligned (implemented in this Rust port) |
| 9 | `C11-acp-strict-json` — C11: the ACP agent reads JSON as serde_json does, not as `JSON.parse` | aligned (implemented in this Rust port) |
| 10 | `C40-handler-errors` — C06, C07, C25, C40: handler errors | aligned (implemented in this Rust port) |
| 11 | `C41-pair-remote-channel` — C41: `pair --remote` when the client and TS channels differ | aligned (implemented in this Rust port) |
| 12 | `CF1-slash-shadow` — CF1: a plugin's slash name never takes another command's | documented (native renderer difference) |
| 13 | `CF3-plugin-prompt` — CF3: a plugin prompt's value on one line, and its description in the host's color | not applicable (native plugin ABI; no JS/Luau host) |
| 14 | `D01-no-plugins` — D01: `--no-plugins` | aligned (implemented in this Rust port) |
| 15 | `D01-plugin-add-tui-notice` — D01: `plugin add` of a TUI package says how opencode-native loads it | not applicable (native plugin ABI; no JS/Luau host) |
| 16 | `D01-upgrade` — D01: `upgrade` upgrades nothing | aligned (implemented in this Rust port) |
| 17 | `D01a-store-core` — D01a: store core differences | aligned (implemented in this Rust port) |
| 18 | `D131-epilogue-untitled` — D131: the exit summary of an untitled session | aligned (implemented in this Rust port) |
| 19 | `D131-update-command` — D131: no "Update OpenCode" command | aligned (implemented in this Rust port) |
| 20 | `DLG07-go-upsell-art` — DLG07: the Go upsell art always takes its 24-bit color path | aligned (implemented in this Rust port) |
| 21 | `DLG10-link-click` — DLG10: a failed open from a link click shows a toast | aligned (implemented in this Rust port) |
| 22 | `DLG11-mcp-dialog` — DLG11: the MCP servers dialog | aligned (implemented in this Rust port) |
| 23 | `DLG13-model-scroll` — DLG13: the model dialog scrolls to the current model | aligned (implemented in this Rust port) |
| 24 | `DLG35-fuzzy-word-accents` — DLG35: fuzzy search with accents in a word of several | aligned (implemented in this Rust port) |
| 25 | `DLG35-select-right-click` — DLG35: select rows ignore a right-click release | aligned (implemented in this Rust port) |
| 26 | `DLG35-select-text-units` — DLG35: select truncation on non-BMP text | aligned (implemented in this Rust port) |
| 27 | `DW6-editor-file-quoted` — DW6: the external editor's file is quoted on Windows | aligned (implemented in this Rust port) |
| 28 | `F01-plugin-click-left-release` — F01: plugin clicks ignore a right-click release | not applicable (native plugin ABI; no JS/Luau host) |
| 29 | `F12-mermaid-leading-row` — F12: no blank row above a diagram that opens a message | aligned (implemented in this Rust port) |
| 30 | `F12b-diagram-layout-errors` — F12a, F12b: a diagram the layout cannot place shows as code | aligned (implemented in this Rust port) |
| 31 | `F13-latex-edge-inputs` — F13: LaTeX edge inputs that TypeScript handles by accident | aligned (implemented in this Rust port) |
| 32 | `F13-latex-leading-row` — F13: no blank row above a formula that opens a message | aligned (implemented in this Rust port) |
| 33 | `F16-plugin-budget-and-restart` — F16: plugin calls are timed | not applicable (native plugin ABI; no JS/Luau host) |
| 34 | `F16-plugin-composer-edits` — F16: a plugin edits the composer, not the focused editor | not applicable (native plugin ABI; no JS/Luau host) |
| 35 | `F16-plugin-contract-gaps` — F16: a plugin's field text in the host's color | not applicable (native plugin ABI; no JS/Luau host) |
| 36 | `F16-plugin-dialog-ends-with-activation` — F16: a plugin's dialog ends with its activation | not applicable (native plugin ABI; no JS/Luau host) |
| 37 | `F16-plugin-failed-route` — F16: the route of a plugin that failed says so | not applicable (native plugin ABI; no JS/Luau host) |
| 38 | `F16-plugin-failure-text` — F16: plugin failure toasts name the plugin; fetch errors carry the body | not applicable (native plugin ABI; no JS/Luau host) |
| 39 | `F16-plugin-fence-margin` — F16: the rows around a fence a renderer draws | not applicable (native plugin ABI; no JS/Luau host) |
| 40 | `F16-plugin-foreground` — F16: a plugin's program in the foreground is a job of its own | not applicable (native plugin ABI; no JS/Luau host) |
| 41 | `F16-plugin-limits` — F16: a plugin's tree is held to limits on host work | not applicable (native plugin ABI; no JS/Luau host) |
| 42 | `F16-plugin-locale` — F16: the locale a plugin is told | not applicable (native plugin ABI; no JS/Luau host) |
| 43 | `F16-plugin-manager-fallback` — F16: the host lists the plugins while the plugin manager has failed | not applicable (native plugin ABI; no JS/Luau host) |
| 44 | `F16-plugin-panic-no-effects` — F16: a plugin call that panics has no effects | not applicable (native plugin ABI; no JS/Luau host) |
| 45 | `F16-plugin-renderer-claims` — F16: renderer claims, and what a plugin's fence falls back to | not applicable (native plugin ABI; no JS/Luau host) |
| 46 | `F16-plugin-storage-keys` — F16: a plugin's dotted storage key has a name of its own | not applicable (native plugin ABI; no JS/Luau host) |
| 47 | `F16-plugin-title` — F16: a plugin's terminal title is cleaned and cut to 4091 bytes | not applicable (native plugin ABI; no JS/Luau host) |
| 48 | `F16-project-plugin-approval` — F16: a project's plugin waits for approval | not applicable (native plugin ABI; no JS/Luau host) |
| 49 | `F16-typescript-plugins-skipped` — F16: TypeScript TUI plugins run by default on the JS host when Bun is found; Luau plugins  | not applicable (native plugin ABI; no JS/Luau host) |
| 50 | `F16-v2-compat-layer` — F16: a V2 TUI plugin on the JS host, through the compatibility layer | not applicable (native plugin ABI; no JS/Luau host) |
| 51 | `G02-print-logs-tui` — G02: `--print-logs` while the full-screen TUI runs | aligned (implemented in this Rust port) |
| 52 | `G11-telemetry` — G11: OpenTelemetry and log files | aligned (implemented in this Rust port) |
| 53 | `G16-shutdown` — G16: shutdown deadline | aligned (implemented in this Rust port) |
| 54 | `H05-theme-error-text` — H05: theme error text for unusual broken themes | aligned (implemented in this Rust port) |
| 55 | `H06-chunked-diff-highlights` — H06: the chunks of a large added file are highlighted one by one | aligned (implemented in this Rust port) |
| 56 | `H06-highlight-queries` — H06: grammars Rust does not link, and grammar versions | aligned (implemented in this Rust port) |
| 57 | `H06-streaming-highlight` — H06: streaming code shows new text before its highlight lands | aligned (implemented in this Rust port) |
| 58 | `K04-unported-slash-commands` — K04: `/restart` is not offered | aligned (implemented in this Rust port) |
| 59 | `L01-jsonc-edge-cases` — L01: JSONC edge cases in broken or unusual files | aligned (implemented in this Rust port) |
| 60 | `L03-config-watch-debounce` — L03: `cli.json` reload is debounced | aligned (implemented in this Rust port) |
| 61 | `L04-migration-prototype-names` — L04: keybind names that are JavaScript object properties | aligned (implemented in this Rust port) |
| 62 | `L06-frecency-invalid-lines` — L06: frecency lines without a path or with unusual values | aligned (implemented in this Rust port) |
| 63 | `M01-mini-shell` — M01, M03, M11, M15: mini shell differences | aligned (implemented in this Rust port) |
| 64 | `M04-mini-prompt` — M04, M09, M13: mini's footer prompt | aligned (implemented in this Rust port) |
| 65 | `M05-mini-requests` — M05: mini's footer views | aligned (implemented in this Rust port) |
| 66 | `M06-mini-covered-deltas` — M06: mini keeps a live delta that occurs in the listed text | aligned (implemented in this Rust port) |
| 67 | `M06-mini-output` — M06, M07, M08, M14: mini's output, settings, spinners, and models | aligned (implemented in this Rust port) |
| 68 | `M07-mini-shell-tools` — M07, M13: `!` shell turns show while `tools` is `hide` | aligned (implemented in this Rust port) |
| 69 | `MS1-bounded-transcript-window` — MS1: the transcript window drops rows on the far side of the view | aligned (implemented in this Rust port) |
| 70 | `N02-sound-output` — N02: where attention sounds go outside the terminal TUI | aligned (implemented in this Rust port) |
| 71 | `N03-status-order` — N03: order between notifications and program status records | aligned (implemented in this Rust port) |
| 72 | `O3-model-row-during-first-read` — O3: a model switch during the first transcript read keeps its row | aligned (implemented in this Rust port) |
| 73 | `O4-edit-during-first-read` — O4: a durable edit during the first transcript read is kept | aligned (implemented in this Rust port) |
| 74 | `O5-text-started-replay` — O5: a part start that the transcript already holds adds no second part | aligned (implemented in this Rust port) |
| 75 | `O50-locale-compare-ascii` — O50: `localeCompare` beyond printable ASCII | aligned (implemented in this Rust port) |
| 76 | `O6-held-message-read` — O6: a single-message read that ends after its transcript ended publishes nothing | aligned (implemented in this Rust port) |
| 77 | `O89-adopt-case-fold` — O89: the adopted subpath under a Windows root that case folding lengthens | aligned (implemented in this Rust port) |
| 78 | `O89-inbox-reconnect` — O89: pending prompts after a reconnect | aligned (implemented in this Rust port) |
| 79 | `O89-jsonl-writes` — O89: the shared stash, history, and frecency files lose as little as Rust alone can | aligned (implemented in this Rust port) |
| 80 | `O89-jump-in-short-transcript` — O89: a message jump lands at the top when the rows fit the view | aligned (implemented in this Rust port) |
| 81 | `O89-list-snapshots` — O89: permission and form lists keep what arrived during their read | aligned (implemented in this Rust port) |
| 82 | `O89-mini-replay-rows` — O89: mini prints each row once after a list | aligned (implemented in this Rust port) |
| 83 | `O89-mini-restored-prompt` — O89: mini prints a restored prompt once | aligned (implemented in this Rust port) |
| 84 | `O89-mini-stderr` — O89: mini writes stderr lines into the scrollback | aligned (implemented in this Rust port) |
| 85 | `O89-mini-subagent-thinking` — O89: mini's subagent reasoning follows `/settings` | aligned (implemented in this Rust port) |
| 86 | `O89-model-switch-previous` — O89: a model switch without `previous` keeps the old model | aligned (implemented in this Rust port) |
| 87 | `O89-older-page` — O89: an older-history page is not stitched onto a list that changed under it | aligned (implemented in this Rust port) |
| 88 | `O89-paste-chip-contrast` — O89: the paste chip keeps dark text in dark mode under the system theme | aligned (implemented in this Rust port) |
| 89 | `O89-paste-over-selection` — O89: a paste chip over a selection marks its own label | aligned (implemented in this Rust port) |
| 90 | `O89-service-stop-pid` — O89: `service stop` checks the registered process before signalling it | aligned (implemented in this Rust port) |
| 91 | `O89-slash-after-interrupt` — O89: a slash command waits for a pending interrupt | aligned (implemented in this Rust port) |
| 92 | `O89-stash-save-toast` — O89: a failed stash save shows a toast | aligned (implemented in this Rust port) |
| 93 | `O89-terminal-text` — O89: untrusted text loses its control characters before it reaches the terminal | aligned (implemented in this Rust port) |
| 94 | `O89-transcript-read-toast` — O89: a failed transcript read shows a toast | aligned (implemented in this Rust port) |
| 95 | `O89-transcript-refresh` — O89: a transcript refresh merges what streamed during it by `durable.seq` | aligned (implemented in this Rust port) |
| 96 | `O92-mini-relist-overflow` — O92: mini bounds the events a resize relist holds | aligned (implemented in this Rust port) |
| 97 | `O92-shell-list` — O92: the shell list keeps shells created and exited during its read | aligned (implemented in this Rust port) |
| 98 | `OT094-blank-row-fg` — OT094: the foreground of a blank row in the compact rail | aligned (implemented in this Rust port) |
| 99 | `OT094-kitty-requery` — OT094: Core queries the Kitty keyboard flags again after pushing them | aligned (implemented in this Rust port) |
| 100 | `OT094-legacy-shift-f3` — OT094: a legacy Shift+F3 report under the Kitty keyboard protocol | aligned (implemented in this Rust port) |
| 101 | `OT1967-screen-256-colors` — OT1967: GNU screen gets 256 colors even with `COLORTERM=truecolor` | aligned (implemented in this Rust port) |
| 102 | `OT1998-notification-osc` — OT1998: notification text stays inside its OSC | aligned (implemented in this Rust port) |
| 103 | `OT2035-clipboard-terminal-last` — OT2035: a copy writes the terminal clipboard after the system clipboard | aligned (implemented in this Rust port) |
| 104 | `OT2042-split-footer-growth` — OT2042: mini's footer growth keeps transcript rows in xterm.js terminals | aligned (implemented in this Rust port) |
| 105 | `OT2049-markdown-engine` — OT2049: Markdown on OpenTUI's native engine | aligned (implemented in this Rust port) |
| 106 | `OT2064-extmark-mouse` — OT2064: when the mouse moves the prompt cursor out of an attachment label | aligned (implemented in this Rust port) |
| 107 | `OT817-super-backspace` — OT817: `super+backspace` deletes to the start of the line in the prompt | aligned (implemented in this Rust port) |
| 108 | `P02-early-enter` — P02: an Enter before the catalogs load is held, not dropped | aligned (implemented in this Rust port) |
| 109 | `P08-zed-system-sqlite` — P08: Zed's selection context needs the system SQLite | aligned (implemented in this Rust port) |
| 110 | `P2-latex-inline` — P.2: Markdown math, and opentui-tex's parser fixes | aligned (implemented in this Rust port) |
| 111 | `P2-latex-opentui-tex` — P.2: opentui-tex's layout, symbols, limits and streaming preview | aligned (implemented in this Rust port) |
| 112 | `P3-mermaid-escape-codes` — P.3: escape sequences in diagram text | aligned (implemented in this Rust port) |
| 113 | `P3-mermaid-gantt-ticks` — P.3: a Gantt axis stops at 10,000 ticks | aligned (implemented in this Rust port) |
| 114 | `P3-mermaid-label-budget` — P.3: a state diagram's label search is bounded | aligned (implemented in this Rust port) |
| 115 | `P3-mermaid-self-nesting` — P.3: a group nested in itself | aligned (implemented in this Rust port) |
| 116 | `P3-mermaid-side-route-row` — P.3: a state transition routed beside the diagram on one row | aligned (implemented in this Rust port) |
| 117 | `S03-never-replace` — S03: the Rust client replaces a running service only on a version mismatch, as the TUI ask | aligned (implemented in this Rust port) |
| 118 | `T08-devtools-channel` — T08: the DevTools bar follows the run-time channel | aligned (implemented in this Rust port) |
| 119 | `T14a-drive-capabilities` — T14a: the Rust drive endpoint has no renderables | aligned (implemented in this Rust port) |
| 120 | `T20-single-line-motion-text` — T20: motion text is one line | aligned (implemented in this Rust port) |
| 121 | `T20-spinner-tick-phase` — T20: spinner tick phase | aligned (implemented in this Rust port) |
| 122 | `T21-toast-replace-merge` — T21: a replacing toast does not keep the old toast's fields | aligned (implemented in this Rust port) |
| 123 | `U01-broken-custom-opencode-theme` — U01: a broken custom `opencode` theme falls back to the built-in one | aligned (implemented in this Rust port) |
| 124 | `V01-history-hint` — V01: "Loading session history…" during a scroll backfill | aligned (implemented in this Rust port) |
| 125 | `V03-markdown-widget` — V03: Markdown on opentui-rust's widget | aligned (implemented in this Rust port) |
| 126 | `V04-reasoning-blocks` — V04: reasoning blocks in source mode | aligned (implemented in this Rust port) |
| 127 | `V18-form-pattern-regex` — V18: form field patterns use Rust regex syntax | aligned (implemented in this Rust port) |
| 128 | `V25-tool-info-edge-inputs` — V25: tool summaries on malformed inputs | aligned (implemented in this Rust port) |
| 129 | `V26-login-unfamiliar-field-answer` — V26: `auth login` answers a field of an unfamiliar type with a selection, where TS cannot | aligned (implemented in this Rust port) |
| 130 | `W01-hand-pointer` — W01: the hand pointer over clickable elements | aligned (implemented in this Rust port) |
| 131 | `W05-session-pane-click-guard` — W05: the session pane's click guard lets presses through | aligned (implemented in this Rust port) |
| 132 | `W11-zed-windows-db` — W11: Zed's database on Windows | aligned (implemented in this Rust port) |
| 133 | `W2-windows-tz` — W2: `TZ` on a Windows without ICU is read in POSIX syntax | aligned (implemented in this Rust port) |
| 134 | `W5-windows-session-pager` — W5: `session list` on Windows pages through the system `more.com` | aligned (implemented in this Rust port) |
| 135 | `W6-windows-hostname` — W6: the lock's `hostname` on Windows is the NetBIOS name | aligned (implemented in this Rust port) |
| 136 | `X02-new-designs-graduated` — X02: the Experiments dialog does not list "New designs" | aligned (implemented in this Rust port) |

See `parity/DEVIATIONS.md` for the summary of accepted scope decisions.
