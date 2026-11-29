import assert from "node:assert/strict"
import { spawn } from "node:child_process"
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises"
import { createServer as createHttpServer } from "node:http"
import { createServer as createNetServer } from "node:net"
import { tmpdir } from "node:os"
import { join, resolve } from "node:path"
import test from "node:test"

const binary = process.env.GTS_BINARY ?? resolve(import.meta.dirname, "../../../target/debug/gts")
const plugin = resolve(import.meta.dirname, "..")

interface ToolCall { name: string; arguments: Record<string, unknown> }

function gts(name: string, args: Record<string, unknown>): ToolCall {
  return { name: "execute", arguments: { code: "return await tools.gts." + name + "(" + JSON.stringify(args) + ")" } }
}

interface ProviderRequest { messages?: Array<{ role?: string; content?: unknown }>; tools?: Array<{ function?: { name?: string } }> }

function sse(tool?: ToolCall, text?: string): string {
  const delta = tool
    ? { role: "assistant", content: null, tool_calls: [{ index: 0, id: "call_" + Math.random().toString(36).slice(2), type: "function", function: { name: tool.name, arguments: JSON.stringify(tool.arguments) } }] }
    : { role: "assistant", content: text ?? "done" }
  const chunk = { id: "chatcmpl-mock", object: "chat.completion.chunk", created: 1, model: "mock", choices: [{ index: 0, delta, finish_reason: tool ? "tool_calls" : "stop" }] }
  return "data: " + JSON.stringify(chunk) + "\n\ndata: [DONE]\n\n"
}

function toolResult(messages: Array<{ role?: string; content?: unknown }>): Record<string, unknown> {
  for (let index = messages.length - 1; index >= 0; index -= 1) {
    const message = messages[index]
    if (message.role !== "tool") continue
    const content = typeof message.content === "string"
      ? message.content
      : Array.isArray(message.content)
        ? message.content.map((part) => typeof part === "object" && part && "text" in part ? String(part.text) : "").join("")
        : ""
    try {
      const value = JSON.parse(content) as unknown
      return value && typeof value === "object" ? value as Record<string, unknown> : {}
    } catch { return {} }
  }
  return {}
}

function scripted(request: ProviderRequest): string {
  const messages = request.messages ?? []
  const names = new Set((request.tools ?? []).map((tool) => tool.function?.name))
  if (!names.has("execute")) return sse(undefined, "Live OpenCode conformance complete")
  const latestUser = [...messages].reverse().find((message) => message.role === "user")
  const prompt = typeof latestUser?.content === "string" ? latestUser.content : ""
  const completed = messages.filter((message) => message.role === "tool").length
  if (prompt.includes("Review attestation:")) {
    const token = /Review attestation:\s*(\S+)/.exec(prompt)?.[1]
    if (!token) return sse(undefined, "missing attestation")
    if (completed === 0) return sse({ name: "write", arguments: { path: "reviews/N-001.md", content: "# Review\n\n节点: N-001\n结论: PASS\nattestation: " + token + "\n" } })
    if (completed === 1) return sse(gts("review_add", { node: "N-001", round: 1, verdict: "PASS", report: "reviews/N-001.md" }))
    return sse(undefined, "review complete")
  }
  if (prompt.includes("LIVE_OBJECT")) {
    if (completed === 0) return sse(gts("start", { node: "N-001" }))
    if (completed === 1) return sse({ name: "write", arguments: { path: "GUIDE.md", content: "# Live guide\n" } })
    if (completed === 2) return sse(gts("produce", { node: "N-001" }))
    return sse(undefined, "object complete")
  }
  const sequence: ToolCall[] = [
    gts("init", { name: "live-docs", kind: "docs" }),
    gts("req_add", { text: "The guide SHALL exist" }),
    gts("req_clarify", { id: "FR-001", question: "Is the guide the final artifact?", answer: "Yes, GUIDE.md is the final artifact" }),
    gts("scenario_add", { requirement: "FR-001", given: "a new user", when: "reads the guide", then: "setup is clear" }),
    gts("node_add", { text: "Write guide", implements: ["FR-001"], artifact: "GUIDE.md" }),
    gts("delivery_set", { final_artifacts: ["GUIDE.md"], global_acceptance: ["guide reviewed"] }),
    gts("host_spawn", { role: "object", task: "LIVE_OBJECT Write GUIDE.md", node: "N-001" }),
    gts("host_wait", { run_id: String(toolResult(messages).session ?? "") }),
    gts("host_spawn", { role: "review", task: "Review N-001", node: "N-001" }),
    gts("host_wait", { run_id: String(toolResult(messages).session ?? "") }),
    gts("semantic_exempt", { frs: ["FR-001"], reason: "documentation-only", owner: "docs-owner" }),
    gts("check", {}),
    gts("deliver", {}),
  ]
  const next = sequence[completed]
  return next ? sse(next) : sse(undefined, "Live OpenCode conformance complete")
}

function delay(milliseconds: number): Promise<void> {
  return new Promise((resolveDelay) => setTimeout(resolveDelay, milliseconds))
}

async function freePort(): Promise<number> {
  const server = createNetServer()
  await new Promise<void>((resolveListen, rejectListen) => {
    server.once("error", rejectListen)
    server.listen(0, "127.0.0.1", resolveListen)
  })
  const address = server.address()
  assert.ok(address && typeof address === "object")
  await new Promise<void>((resolveClose, rejectClose) => server.close((error) => error ? rejectClose(error) : resolveClose()))
  return address.port
}

async function api(base: string, path: string, password: string, init?: RequestInit): Promise<unknown> {
  const authorization = "Basic " + Buffer.from("opencode:" + password).toString("base64")
  const response = await fetch(base + path, { ...init, signal: init?.signal ?? AbortSignal.timeout(30_000), headers: { "content-type": "application/json", authorization, ...init?.headers } })
  const text = await response.text()
  if (!response.ok) throw new Error("OpenCode API " + path + " failed with " + response.status + ": " + text)
  return text ? JSON.parse(text) as unknown : undefined
}

function redacted(output: string): string {
  return output.replace(/server password \S+/g, "server password [REDACTED]")
}

async function waitUntilReady(base: string, child: ReturnType<typeof spawn>, stdout: () => string, stderr: () => string): Promise<string> {
  const deadline = Date.now() + 20_000
  while (Date.now() < deadline) {
    if (child.exitCode !== null || child.signalCode !== null) throw new Error("OpenCode server exited before readiness: " + redacted(stderr() + "\n" + stdout()))
    const password = /server password (\S+)/.exec(stdout())?.[1]
    if (password) {
      try {
        await api(base, "/api/info", password)
        return password
      } catch {
        // The listener can announce its credentials before the API is ready.
      }
    }
    await delay(50)
  }
  throw new Error("OpenCode server did not become ready: " + redacted(stderr() + "\n" + stdout()))
}

test("real OpenCode process executes the thin adapter with a local mock provider", { skip: process.env.GTS_LIVE_OPENCODE !== "1", timeout: 60_000 }, async () => {
  const root = await mkdtemp(join(tmpdir(), "gts-live-opencode-"))
  const requests: ProviderRequest[] = []
  const provider = createHttpServer((request, response) => {
    let body = ""
    request.setEncoding("utf8")
    request.on("data", (chunk) => { body += chunk })
    request.on("end", () => {
      requests.push(JSON.parse(body) as ProviderRequest)
      try {
        response.writeHead(200, { "content-type": "text/event-stream", "cache-control": "no-cache" })
        response.end(scripted(requests[requests.length - 1]))
      } catch (error) {
        response.writeHead(500, { "content-type": "application/json" })
        response.end(JSON.stringify({ error: error instanceof Error ? error.message : String(error) }))
      }
    })
  })
  await new Promise<void>((resolveListen) => provider.listen(0, "127.0.0.1", resolveListen))
  const providerAddress = provider.address()
  assert.ok(providerAddress && typeof providerAddress === "object")
  let child: ReturnType<typeof spawn> | undefined
  let stdout = ""
  let stderr = ""
  try {
    await mkdir(join(root, ".opencode-config"))
    await writeFile(join(root, "opencode.jsonc"), JSON.stringify({
      $schema: "https://opencode.ai/config.json",
      model: "mock/script",
      default_agent: "build",
      plugins: [{ package: plugin, options: { binary, workspace: root } }],
      providers: {
        mock: {
          name: "Mock",
          package: "@opencode/ai/providers/openai-compatible",
          settings: { baseURL: "http://127.0.0.1:" + providerAddress.port + "/v1" },
          models: { script: { name: "Script" } },
        },
      },
      agents: {
        review: { description: "Review the produced artifact without changing it", mode: "subagent" },
      },
      permissions: [
        { action: "subagent", resource: "*", effect: "allow" },
        { action: "edit", resource: "*", effect: "allow" },
        { action: "shell", resource: "*", effect: "deny" },
      ],
    }, null, 2))
    const env = { ...process.env }
    for (const key of Object.keys(env)) if (key.startsWith("OPENCODE_")) delete env[key]
    env.OPENCODE_CONFIG_DIR = join(root, ".opencode-config")
    env.OPENCODE_DISABLE_AUTOUPDATE = "1"
    env.OPENCODE_DISABLE_MODELS_FETCH = "1"
    const port = await freePort()
    const base = "http://127.0.0.1:" + port
    const serverChild = spawn("opencode", ["serve", "--hostname", "127.0.0.1", "--port", String(port)], {
      cwd: root,
      env,
      stdio: ["ignore", "pipe", "pipe"],
    })
    child = serverChild
    const serverStdout = serverChild.stdout
    const serverStderr = serverChild.stderr
    assert.ok(serverStdout)
    assert.ok(serverStderr)
    serverStdout.setEncoding("utf8")
    serverStderr.setEncoding("utf8")
    serverStdout.on("data", (chunk) => { stdout += chunk })
    serverStderr.on("data", (chunk) => { stderr += chunk })
    const password = await waitUntilReady(base, serverChild, () => stdout, () => stderr)

    const created = await api(base, "/api/session", password, {
      method: "POST",
      body: JSON.stringify({ title: "goodtime live conformance", agent: "build", location: { directory: root } }),
    }) as { data: { id: string; location: { directory: string } } }
    assert.equal(created.data.location.directory, root)
    await api(base, "/api/session/" + created.data.id + "/prompt", password, {
      method: "POST",
      body: JSON.stringify({ text: "LIVE_META Initialize and deliver the docs workflow" }),
    })
    await api(base, "/api/experimental/session/" + created.data.id + "/wait", password, { method: "POST", body: "{}" })

    assert.ok(requests.length > 0, "local mock provider received no model requests")
    const toolNames = requests.flatMap((request) => (request.tools ?? []).map((tool) => tool.function?.name ?? ""))
    assert.ok(toolNames.includes("execute"), "Code Mode was not exposed to the model: " + JSON.stringify(toolNames))
    const messages = await api(base, "/api/session/" + created.data.id + "/message?limit=200", password) as { data: unknown[] }
    assert.match(JSON.stringify(messages), /Live OpenCode conformance complete/)
    const events = await readFile(join(root, ".goodtime/events.ndjson"), "utf8")
    const types = events.trim().split("\n").map((line) => (JSON.parse(line) as { body?: { type?: string } }).body?.type).filter((type): type is string => typeof type === "string")
    assert.ok(types.includes("session_started"))
    assert.ok(types.includes("review"))
    assert.ok(types.includes("delivered"))
    assert.ok(requests.length >= 13, "expected the full scripted workflow, received " + requests.length + " model requests")
  } finally {
    if (child && child.exitCode === null && child.signalCode === null) {
      child.kill("SIGTERM")
      await new Promise<void>((resolveExit) => child!.once("exit", () => resolveExit()))
    }
    await new Promise<void>((resolveClose) => provider.close(() => resolveClose()))
    await rm(root, { recursive: true, force: true })
  }
})
