import type { Context } from "@opencode/plugin/promise/plugin"
import { realpath } from "node:fs/promises"
import { resolve } from "node:path"
import { registerTools } from "./tools.js"

export { BrokerRuntime } from "./runtime.js"
export { OpenCodeHost, childMetadata } from "./host.js"

export default {
  id: "goodtime-spec",
  async setup(ctx: Context) {
    const options = ctx.options as {
      binary?: string
      workspace?: string
      agents?: { meta?: string; object?: string; review?: string }
      allowEvidence?: boolean
    }
    const workspace = await realpath(resolve(options.workspace ?? ctx.location.directory))
    const handle = await registerTools(ctx, {
      binary: options.binary ?? "gts",
      workspace,
      metaAgent: options.agents?.meta ?? "build",
      agents: {
        object: options.agents?.object ?? "build",
        review: options.agents?.review ?? "review",
      },
      allowEvidence: options.allowEvidence === true,
    })
    return handle.close
  },
}
