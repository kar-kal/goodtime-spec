import assert from "node:assert/strict"
import { readFileSync } from "node:fs"
import { join } from "node:path"
import test from "node:test"

function versionAtLeast(version: string, minimum: [number, number, number]): boolean {
  if (!/^\d+\.\d+\.\d+$/.test(version)) return false
  const actual = version.split(".").map((part) => Number.parseInt(part, 10))
  for (let index = 0; index < minimum.length; index += 1) {
    if (actual[index] > minimum[index]) return true
    if (actual[index] < minimum[index]) return false
  }
  return true
}

test("OpenCode plugin dependency is patched and lockfile/install stay synchronized", () => {
  const root = join(import.meta.dirname, "..")
  const manifest = JSON.parse(readFileSync(join(root, "package.json"), "utf8")) as {
    dependencies: Record<string, string>
    overrides: Record<string, string>
  }
  const lock = JSON.parse(readFileSync(join(root, "package-lock.json"), "utf8")) as {
    packages: Record<string, { version?: string; dependencies?: Record<string, string> }>
  }
  const installed = JSON.parse(readFileSync(join(root, "node_modules/@opencode/plugin/package.json"), "utf8")) as { version: string }
  const gaxios = JSON.parse(readFileSync(join(root, "node_modules/gaxios/package.json"), "utf8")) as { version: string }
  const metadata = JSON.parse(readFileSync(join(root, "node_modules/gcp-metadata/package.json"), "utf8")) as { version: string }
  const declared = manifest.dependencies["@opencode/plugin"]
  assert.equal(lock.packages[""]?.dependencies?.["@opencode/plugin"], declared)
  assert.equal(lock.packages["node_modules/@opencode/plugin"]?.version, declared)
  assert.equal(installed.version, declared)
  assert.equal(gaxios.version, "7.3.1")
  assert.equal(metadata.version, "8.1.4")
  assert.ok(versionAtLeast(declared, [2, 4, 3]), "OpenCode plugin must include the 2.4.3 patch")
  assert.equal(manifest.overrides.gaxios, "7.3.1")
  assert.equal(manifest.overrides["gcp-metadata"], "8.1.4")
  const gaxiosResolutions = Object.entries(lock.packages).filter(([path]) => path.endsWith("node_modules/gaxios"))
  assert.ok(gaxiosResolutions.length > 0)
  for (const [, entry] of gaxiosResolutions) assert.equal(entry.version, "7.3.1")
  assert.equal(lock.packages["node_modules/gcp-metadata"]?.version, "8.1.4")
})

test("Google auth and metadata modules load with the approved overrides", async () => {
  const metadata = await import("gcp-metadata")
  const auth = await import("google-auth-library")
  assert.equal(typeof metadata.isAvailable, "function")
  assert.equal(typeof auth.GoogleAuth, "function")
})
