# Accepted deviations from the TypeScript implementation

| Area | Deviation | Reason | Status |
|---|---|---|---|
| Desktop/web app | `packages/app`, `packages/desktop` not ported | Terminal-first Rust client; explicit scope decision | accepted |
| Syntax trees | Two status-bar lines verified against TS cell fixtures; full screen snapshots generated from the Rust renderer | No recorded TS frames for every screen | accepted |
| Providers | Live vendor API calls not exercised | No API keys in the build environment; exact wire formats tested locally | accepted |
| Image/video tools | Record requests, return metadata | No image/video model endpoints wired | accepted |
| Search | Uses `OPENCODE_SEARCH_URL` | No bundled search provider key | accepted |
| Patch tool | Simple unified diff, not every TS edge case | Deliberately minimal parser | accepted |
| MCP | stdio JSON-RPC subset (tools/resources/prompts) | WebSocket/SSE transports not part of the slice | accepted |
