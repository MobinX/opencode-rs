// Native Bun inference helper: reproduces the exact TypeScript opencode request.
// Reads {"model","messages","tools","session","project"} from stdin, prints SSE chunks.
const input = await Bun.stdin.text()
const req = JSON.parse(input || "{}")
const session = req.session ?? "ses_local"
const project = req.project ?? "prj_local"
const headers: Record<string, string> = {
  authorization: "Bearer public",
  "content-type": "application/json",
  "user-agent": "opencode/local/local/cli",
  "x-opencode-client": "cli",
  "x-opencode-project": project,
  "x-opencode-session": session,
  "x-opencode-session-id": session,
  "x-session-affinity": session,
  "x-session-id": session,
}
const body: Record<string, unknown> = {
  model: req.model ?? "hy4-flash-free",
  messages: req.messages ?? [{ role: "user", content: "Say OK" }],
  stream: true,
  promptCacheKey: session,
}
if (req.tools) body.tools = req.tools
const response = await fetch("https://opencode.ai/inference/openai/v1/chat/completions", {
  method: "POST",
  headers,
  body: JSON.stringify(body),
})
if (!response.ok || !response.body) {
  console.error("STATUS", response.status, await response.text())
  process.exit(1)
}
const reader = response.body.getReader()
const decoder = new TextDecoder()
while (true) {
  const { done, value } = await reader.read()
  if (done) break
  process.stdout.write(decoder.decode(value, { stream: true }))
}
