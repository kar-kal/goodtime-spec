import { spawn } from "node:child_process"
import { createInterface } from "node:readline"

export const PROTOCOL_VERSION = "goodtime-spec.host/v1"
export const MAX_FRAME_BYTES = 1024 * 1024

export type ActorRole = "meta" | "object" | "review" | "operator"
export interface ActorIdentity { role: ActorRole; session: string }
export interface RpcRequest { jsonrpc: "2.0"; id: number; method: string; params: unknown }
interface RpcResponse { jsonrpc: "2.0"; id: number; result?: unknown; error?: { code: number; message: string } }

interface Pending {
  resolve: (value: unknown) => void
  reject: (error: Error) => void
  timer: NodeJS.Timeout
}

export class RpcError extends Error {
  constructor(readonly code: number, message: string) { super(message) }
}

export interface RuntimeOptions {
  binary: string
  workspace: string
  capabilities: string[]
  timeoutMs?: number
}

export class BrokerRuntime {
  private readonly child: ReturnType<typeof spawn>
  private readonly pending = new Map<number, Pending>()
  private readonly lines: ReturnType<typeof createInterface>
  private nextID = 0
  private closed = false
  private closePromise?: Promise<void>

  private constructor(child: ReturnType<typeof spawn>, lines: ReturnType<typeof createInterface>, private readonly options: RuntimeOptions) {
    this.child = child
    this.lines = lines
    lines.on("line", (line) => this.onLine(line))
    child.on("error", (error) => {
      this.closed = true
      this.rejectPending(error)
    })
    child.on("exit", (code, signal) => {
      this.closed = true
      this.rejectPending(new RpcError(-32000, "broker exited with code " + String(code) + (signal ? " signal " + signal : "")))
    })
  }

  static async start(options: RuntimeOptions): Promise<BrokerRuntime> {
    const child = spawn(options.binary, ["--root", options.workspace, "plugin-host"], {
      cwd: options.workspace,
      stdio: ["pipe", "pipe", "pipe"],
      env: process.env,
    })
    child.stderr?.resume()
    const lines = createInterface({ input: child.stdout, crlfDelay: Infinity })
    const runtime = new BrokerRuntime(child, lines, options)
    try {
      await runtime.call("initialize", { protocol: PROTOCOL_VERSION, capabilities: options.capabilities }, 15_000)
      return runtime
    } catch (error) {
      await runtime.close()
      throw error
    }
  }

  async call(method: string, params: unknown, timeoutMs = this.options.timeoutMs ?? 600_000): Promise<unknown> {
    if (this.closed) throw new RpcError(-32000, "broker is closed")
    if (!this.child.stdin) throw new RpcError(-32000, "broker stdin is unavailable")
    const id = ++this.nextID
    const request: RpcRequest = { jsonrpc: "2.0", id, method, params }
    const frame = JSON.stringify(request) + "\n"
    if (Buffer.byteLength(frame, "utf8") > MAX_FRAME_BYTES) {
      throw new RpcError(-32000, "broker request exceeds frame limit")
    }
    return await new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(id)
        reject(new RpcError(-32000, "broker request timed out: " + method))
      }, timeoutMs)
      this.pending.set(id, { resolve, reject, timer })
      this.child.stdin!.write(frame, (error) => {
        if (!error) return
        clearTimeout(timer)
        this.pending.delete(id)
        reject(error)
      })
    })
  }

  async invoke(actor: ActorIdentity, command: string, args: Record<string, unknown>, operationID?: string): Promise<unknown> {
    return await this.call("app.invoke", { actor, command, args, operation_id: operationID })
  }

  async spawn(actor: ActorIdentity, role: "object" | "review", session: string, node: string, parent: string, operationID?: string): Promise<unknown> {
    return await this.call("spawn", { actor, role, session, node, parent, operation_id: operationID })
  }

  async wait(session: string): Promise<unknown> {
    return await this.call("wait", { session })
  }

  async cancel(actor: ActorIdentity, session: string, reason: string, operationID?: string, timeoutMs?: number): Promise<unknown> {
    return await this.call("cancel", { actor, session, reason, operation_id: operationID }, timeoutMs)
  }

  async approvalChallenge(actor: ActorIdentity, gate: string, operationID?: string): Promise<{ token: string; details: string; tree_sha256: string }> {
    return await this.call("approval.challenge", { actor, gate, operation_id: operationID }) as { token: string; details: string; tree_sha256: string }
  }

  async approve(actor: ActorIdentity, gate: string, approvedBy: string, token: string, details: string, operationID?: string): Promise<unknown> {
    return await this.call("approval.approve", { actor, gate, approved_by: approvedBy, token, details, operation_id: operationID })
  }

  close(): Promise<void> {
    if (this.closePromise) return this.closePromise
    this.closed = true
    this.rejectPending(new RpcError(-32000, "broker is closed"))
    this.child.stdin?.end()
    this.closePromise = new Promise<void>((resolve) => {
      let settled = false
      const finish = () => {
        if (settled) return
        settled = true
        clearTimeout(timer)
        this.lines.close()
        resolve()
      }
      const timer = setTimeout(() => {
        if (this.child.exitCode === null && this.child.signalCode === null) this.child.kill("SIGTERM")
        finish()
      }, 5_000)
      if (this.child.exitCode !== null || this.child.signalCode !== null) finish()
      else this.child.once("exit", finish)
    })
    return this.closePromise
  }

  private rejectPending(error: Error): void {
    for (const pending of this.pending.values()) {
      clearTimeout(pending.timer)
      pending.reject(error)
    }
    this.pending.clear()
  }

  private onLine(line: string): void {
    if (Buffer.byteLength(line, "utf8") > MAX_FRAME_BYTES) {
      this.rejectPending(new RpcError(-32000, "broker response exceeds frame limit"))
      void this.close()
      return
    }
    let response: RpcResponse
    try { response = JSON.parse(line) as RpcResponse } catch (error) {
      this.rejectPending(error instanceof Error ? error : new Error("invalid broker response"))
      void this.close()
      return
    }
    if (response.jsonrpc !== "2.0" || !Number.isSafeInteger(response.id) || (response.result === undefined && response.error === undefined) || (response.result !== undefined && response.error !== undefined)) {
      this.rejectPending(new RpcError(-32000, "invalid broker response envelope"))
      void this.close()
      return
    }
    const pending = this.pending.get(response.id)
    if (!pending) return
    this.pending.delete(response.id)
    clearTimeout(pending.timer)
    if (response.error) pending.reject(new RpcError(response.error.code, response.error.message))
    else pending.resolve(response.result)
  }
}
