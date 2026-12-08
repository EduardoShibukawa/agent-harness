// SPEC-H48:AC-1 — dropForeignVenv tests
import { mkdtempSync, rmSync, realpathSync, writeFileSync } from "node:fs"
import { join } from "node:path"
import { test, expect, beforeEach, afterEach, describe } from "bun:test"
import { dropForeignVenv, safeReal, topLevel } from "./agent_shim.ts"

function tempDir(prefix = "hkit_test_"): string {
  return realpathSync(mkdtempSync(join("/tmp", prefix)))
}

function withEnv(env: Record<string, string | undefined>, fn: () => void): void {
  const old = { ...process.env }
  for (const k of Object.keys(env)) {
    if (env[k] === undefined) delete process.env[k]
    else process.env[k] = env[k]
  }
  try {
    fn()
  } finally {
    for (const k of Object.keys(process.env)) delete process.env[k]
    for (const [k, v] of Object.entries(old)) process.env[k] = v
  }
}

describe("safeReal", () => {
  test("returns realpath for existing path", () => {
    const dir = tempDir()
    expect(safeReal(dir)).toBe(dir)
  })
  test("falls back to resolve for non-existing path", () => {
    expect(safeReal("/nonexistent/path")).toBe("/nonexistent/path")
  })
})

describe("topLevel", () => {
  let repo: string
  beforeEach(() => {
    repo = tempDir("git_")
    // init git repo
    const { execSync } = require("node:child_process")
    execSync("git init -q", { cwd: repo, stdio: "ignore" })
    execSync("git config user.name test", { cwd: repo, stdio: "ignore" })
    execSync("git config user.email test@test", { cwd: repo, stdio: "ignore" })
    writeFileSync(join(repo, "README.md"), "# test")
    execSync("git add -A", { cwd: repo, stdio: "ignore" })
    execSync("git commit -qm init", { cwd: repo, stdio: "ignore" })
  })
  afterEach(() => {
    rmSync(repo, { recursive: true, force: true })
  })
  test("returns git toplevel for repo root", () => {
    expect(topLevel(repo)).toBe(repo)
  })
  test("returns git toplevel for subdirectory", () => {
    const sub = join(repo, "sub", "dir")
    require("node:fs").mkdirSync(sub, { recursive: true })
    expect(topLevel(sub)).toBe(repo)
  })
  test("returns null outside git repo", () => {
    const outside = tempDir("outside_")
    expect(topLevel(outside)).toBeNull()
    rmSync(outside, { recursive: true, force: true })
  })
})

describe("dropForeignVenv", () => {
  let repo: string
  let venvInside: string
  let venvForeign: string
  let venvSibling: string

  beforeEach(() => {
    repo = tempDir("repo_")
    const { execSync } = require("node:child_process")
    execSync("git init -q", { cwd: repo, stdio: "ignore" })
    execSync("git config user.name test", { cwd: repo, stdio: "ignore" })
    execSync("git config user.email test@test", { cwd: repo, stdio: "ignore" })
    writeFileSync(join(repo, "README.md"), "# test")
    execSync("git add -A", { cwd: repo, stdio: "ignore" })
    execSync("git commit -qm init", { cwd: repo, stdio: "ignore" })

    venvInside = join(repo, ".venv")
    require("node:fs").mkdirSync(join(venvInside, "bin"), { recursive: true })

    venvForeign = tempDir("foreign_venv_")
    require("node:fs").mkdirSync(join(venvForeign, "bin"), { recursive: true })

    const siblingRoot = join("/tmp", `sibling_${Date.now()}`)
    require("node:fs").mkdirSync(siblingRoot, { recursive: true })
    execSync("git init -q", { cwd: siblingRoot, stdio: "ignore" })
    execSync("git config user.name test", { cwd: siblingRoot, stdio: "ignore" })
    execSync("git config user.email test@test", { cwd: siblingRoot, stdio: "ignore" })
    writeFileSync(join(siblingRoot, "README.md"), "# sibling")
    execSync("git add -A", { cwd: siblingRoot, stdio: "ignore" })
    execSync("git commit -qm init", { cwd: siblingRoot, stdio: "ignore" })
    venvSibling = join(siblingRoot, ".venv")
    require("node:fs").mkdirSync(join(venvSibling, "bin"), { recursive: true })
  })

  afterEach(() => {
    rmSync(repo, { recursive: true, force: true })
    rmSync(venvForeign, { recursive: true, force: true })
    const siblingRoot = require("node:path").dirname(venvSibling)
    rmSync(siblingRoot, { recursive: true, force: true })
  })

  test("foreign venv is removed from env and PATH, path returned", () => {
    const env = {
      VIRTUAL_ENV: venvForeign,
      VIRTUAL_ENV_PROMPT: "(venv) ",
      PATH: `${join(venvForeign, "bin")}:/usr/bin:/bin`,
      HKIT_KEEP_VENV: undefined,
    }
    const result = dropForeignVenv(env, repo, topLevel)
    expect(result).toBe(venvForeign)
    expect(env.VIRTUAL_ENV).toBeUndefined()
    expect(env.VIRTUAL_ENV_PROMPT).toBeUndefined()
    expect(env.PATH).toBe("/usr/bin:/bin")
  })

  test("venv inside the repo is kept", () => {
    const env = {
      VIRTUAL_ENV: venvInside,
      PATH: `${join(venvInside, "bin")}:/usr/bin`,
    }
    const result = dropForeignVenv(env, repo, topLevel)
    expect(result).toBeNull()
    expect(env.VIRTUAL_ENV).toBe(venvInside)
    expect(env.PATH).toBe(`${join(venvInside, "bin")}:/usr/bin`)
  })

  test("unset VIRTUAL_ENV gives no change, topLevel not called", () => {
    let topLevelCalled = false
    const spyTopLevel = (cwd: string) => {
      topLevelCalled = true
      return topLevel(cwd)
    }
    const env = { PATH: "/usr/bin:/bin" }
    const result = dropForeignVenv(env, repo, spyTopLevel)
    expect(result).toBeNull()
    expect(env.VIRTUAL_ENV).toBeUndefined()
    expect(env.PATH).toBe("/usr/bin:/bin")
    expect(topLevelCalled).toBe(false)
  })

  test("HKIT_KEEP_VENV=1 gives no change", () => {
    const env = {
      VIRTUAL_ENV: venvForeign,
      HKIT_KEEP_VENV: "1",
      PATH: `${join(venvForeign, "bin")}:/usr/bin`,
    }
    const result = dropForeignVenv(env, repo, topLevel)
    expect(result).toBeNull()
    expect(env.VIRTUAL_ENV).toBe(venvForeign)
    expect(env.PATH).toBe(`${join(venvForeign, "bin")}:/usr/bin`)
  })

  test("deleted foreign venv is still removed", () => {
    require("node:fs").rmSync(venvForeign, { recursive: true, force: true })
    const env = {
      VIRTUAL_ENV: venvForeign,
      PATH: `${join(venvForeign, "bin")}:/usr/bin`,
    }
    const result = dropForeignVenv(env, repo, topLevel)
    expect(result).toBe(venvForeign)
    expect(env.VIRTUAL_ENV).toBeUndefined()
    expect(env.PATH).toBe("/usr/bin")
  })

  test("sibling <root>-other/.venv is foreign", () => {
    const env = {
      VIRTUAL_ENV: venvSibling,
      PATH: `${join(venvSibling, "bin")}:/usr/bin`,
    }
    const result = dropForeignVenv(env, repo, topLevel)
    expect(result).toBe(venvSibling)
    expect(env.VIRTUAL_ENV).toBeUndefined()
    expect(env.PATH).toBe("/usr/bin")
  })

  test("topLevel returning null falls back to cwd", () => {
    const failingTopLevel = () => null
    const env = {
      VIRTUAL_ENV: venvForeign,
      PATH: `${join(venvForeign, "bin")}:/usr/bin`,
    }
    const result = dropForeignVenv(env, repo, failingTopLevel)
    expect(result).toBe(venvForeign)
    expect(env.VIRTUAL_ENV).toBeUndefined()
    expect(env.PATH).toBe("/usr/bin")
  })

  test("throwing topLevel returns null with env unchanged", () => {
    const throwingTopLevel = () => {
      throw new Error("git failed")
    }
    const env = {
      VIRTUAL_ENV: venvForeign,
      PATH: `${join(venvForeign, "bin")}:/usr/bin`,
    }
    const result = dropForeignVenv(env, repo, throwingTopLevel)
    expect(result).toBeNull()
    expect(env.VIRTUAL_ENV).toBe(venvForeign)
    expect(env.PATH).toBe(`${join(venvForeign, "bin")}:/usr/bin`)
  })

  test("PATH entries with trailing slashes are normalized and removed", () => {
    const env = {
      VIRTUAL_ENV: venvForeign,
      PATH: `${join(venvForeign, "bin")}/:/usr/bin:/bin/`,
    }
    const result = dropForeignVenv(env, repo, topLevel)
    expect(result).toBe(venvForeign)
    expect(env.PATH).toBe("/usr/bin:/bin")
  })

  test("PATH entries with trailing slashes are normalized and removed", () => {
    const env = {
      VIRTUAL_ENV: venvForeign,
      PATH: `${join(venvForeign, "bin")}/:/usr/bin:/bin/`,
    }
    const result = dropForeignVenv(env, repo, topLevel)
    expect(result).toBe(venvForeign)
    expect(env.PATH).toBe("/usr/bin:/bin")
  })

  test("VIRTUAL_ENV_PROMPT is also deleted", () => {
    const env = {
      VIRTUAL_ENV: venvForeign,
      VIRTUAL_ENV_PROMPT: "(myvenv) ",
      PATH: "/usr/bin",
    }
    const result = dropForeignVenv(env, repo, topLevel)
    expect(result).toBe(venvForeign)
    expect(env.VIRTUAL_ENV_PROMPT).toBeUndefined()
  })
})

// SPEC-H48:AC-1 — end-to-end test: Bun.spawn must receive env: process.env
// so that dropForeignVenv's deletions actually reach the child process.
describe("SPEC-H48:AC-1 — e2e: cleaned env reaches the child process", () => {
  let testDir: string
  let fakeAgent: string
  let foreignVenv: string
  let foreignVenvBin: string
  const shimPath = join(import.meta.dir, "agent_shim.ts")

  beforeEach(() => {
    testDir = tempDir("e2e_")
    // Create foreign venv OUTSIDE testDir so dropForeignVenv sees it as foreign
    foreignVenv = tempDir("foreign_venv_")
    foreignVenvBin = join(foreignVenv, "bin")
    require("node:fs").mkdirSync(foreignVenvBin, { recursive: true })
    // Create a fake "real agent" that prints its VIRTUAL_ENV
    fakeAgent = join(testDir, "fake_agent.sh")
    writeFileSync(fakeAgent, `#!/bin/sh
echo "child VIRTUAL_ENV=\${VIRTUAL_ENV:-unset}"
`, { mode: 0o755 })
  })

  afterEach(() => {
    rmSync(testDir, { recursive: true, force: true })
    rmSync(foreignVenv, { recursive: true, force: true })
  })

  async function runShim(env: Record<string, string>): Promise<{ stdout: string; stderr: string; exitCode: number }> {
    const proc = Bun.spawn(["bun", "run", shimPath], {
      cwd: testDir, // outside any git repo/harness.yaml -> Gate 4 fails open into run([REAL])
      env: { ...process.env, HKIT_BIN: process.execPath, ...env },
      stdout: "pipe",
      stderr: "pipe",
    })
    const [stdout, stderr] = await Promise.all([
      new Response(proc.stdout).text(),
      new Response(proc.stderr).text(),
    ])
    const exitCode = await proc.exited
    return { stdout, stderr, exitCode }
  }

  test("foreign VIRTUAL_ENV is dropped and child sees unset", async () => {
    const { stdout, stderr } = await runShim({
      HKIT_AGENT_REAL: fakeAgent,
      ORCA_AGENT_SESSION_ID: "test-session",
      VIRTUAL_ENV: foreignVenv,
      PATH: `${foreignVenvBin}:${process.env.PATH}`,
    })
    expect(stdout).toContain("child VIRTUAL_ENV=unset")
    expect(stderr).toContain("dropped foreign VIRTUAL_ENV=")
  })

  test("HKIT_KEEP_VENV=1 preserves VIRTUAL_ENV in child", async () => {
    const { stdout, stderr } = await runShim({
      HKIT_AGENT_REAL: fakeAgent,
      ORCA_AGENT_SESSION_ID: "test-session",
      VIRTUAL_ENV: foreignVenv,
      PATH: `${foreignVenvBin}:${process.env.PATH}`,
      HKIT_KEEP_VENV: "1",
    })
    expect(stdout).toContain(`child VIRTUAL_ENV=${foreignVenv}`)
    expect(stderr).not.toContain("dropped foreign VIRTUAL_ENV")
  })
})