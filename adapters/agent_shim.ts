#!/usr/bin/env bun
// hkit host-level agent trace shim for @AGENT_NAME@ (installed by `hkit install-user`).
// HKIT_AGENT_SHIM=@AGENT_NAME@  (marker: `hkit install-user` refreshes this file)
// Orca launches `@AGENT_NAME@` from PATH; this shim ensures the agent process is
// born inside `hkit run wrap` when the session is traceable. Four gates, all fail-open:
//   1. HKIT_NO_WRAP=1 or hkit missing          -> exec real binary
//   2. no ORCA_AGENT_SESSION_ID (plain CLI)    -> exec real binary
//   3. utility subcommand (models/help/...)    -> exec real binary
//   4. no harness.yaml within 12 levels upward -> exec real binary
//   5. otherwise -> hkit run wrap --agent @AGENT_NAME@ -- <real binary> <args>
// Install contract: the real binary lives at @REAL_PATH@.
// The installer rewrites the shebang to a resolved bun path: `env bun` resolves
// to a mise shim that fails outside a mise-pinned cwd, which would break the
// fail-open contract. Override with HKIT_BUN_BIN at install time.

import { existsSync, readFileSync, statSync } from "node:fs"
import { dirname, join } from "node:path"

const REAL = process.env.HKIT_AGENT_REAL || "@REAL_PATH@"
const HKIT = process.env.HKIT_BIN || `${process.env.HOME}/.local/bin/hkit`
const args = process.argv.slice(2)
const UTILITY = new Set([
  "models", "--help", "-h", "--version", "-V", "help", "auth", "mcp",
])

function isExecutable(p: string): boolean {
  if (!existsSync(p)) return false
  try {
    return (statSync(p).mode & 0o111) !== 0
  } catch {
    return false
  }
}

function harnessPathUpward(): string | null {
  let dir = process.cwd()
  for (let i = 0; i < 12 && dir !== "/"; i++) {
    const candidate = join(dir, "harness.yaml")
    if (existsSync(candidate)) return candidate
    dir = dirname(dir)
  }
  return null
}

function harnessUpward(): boolean {
  return harnessPathUpward() !== null
}

// SPEC-H31:AC-5 — read only the local `context_map.enabled` flag; fail open.
function contextMapEnabled(harnessPath: string): boolean {
  try {
    let inBlock = false
    let blockIndent = -1
    for (const line of readFileSync(harnessPath, "utf8").split(/\r?\n/)) {
      const trimmed = line.trim()
      if (!trimmed || trimmed.startsWith("#")) continue
      const indent = line.length - line.trimStart().length
      if (trimmed.startsWith("context_map:")) {
        const inline = trimmed.slice("context_map:".length).trim()
        if (inline) return /\benabled\s*:\s*true\b/.test(inline)
        inBlock = true
        blockIndent = indent
        continue
      }
      if (inBlock) {
        if (indent <= blockIndent) {
          inBlock = false
          continue
        }
        if (trimmed.startsWith("enabled:")) {
          return trimmed.slice("enabled:".length).trim().toLowerCase() === "true"
        }
      }
    }
  } catch {
    return false
  }
  return false
}

async function symbolMapSetup(): Promise<void> {
  const harnessPath = harnessPathUpward()
  if (!harnessPath || !contextMapEnabled(harnessPath)) return
  try {
    const proc = Bun.spawn([HKIT, "symbol-map", "--repo", dirname(harnessPath), "--setup"], {
      stdio: ["ignore", "ignore", "inherit"],
    })
    await proc.exited
  } catch {
    // Fail open: setup is best-effort and must never block the agent.
  }
}

async function run(cmd: string[]): Promise<never> {
  const proc = Bun.spawn(cmd, { stdio: ["inherit", "inherit", "inherit"] })
  const relay = (sig: "SIGTERM" | "SIGINT") => {
    try {
      proc.kill(sig)
    } catch {
      // child already exited
    }
  }
  process.on("SIGTERM", () => relay("SIGTERM"))
  process.on("SIGINT", () => relay("SIGINT"))
  const code = await proc.exited
  process.exit(code)
}

async function main() {
  // Gate 1: opt-out or missing hkit -> fail open.
  if (process.env.HKIT_NO_WRAP || !isExecutable(HKIT)) return run([REAL, ...args])
  // Gate 2: no traceable session -> fail open.
  if (!process.env.ORCA_AGENT_SESSION_ID) return run([REAL, ...args])
  // Gate 3: discovery/help/version/auth/mcp calls are short-lived utility
  // invocations, not agent sessions. Wrapping them spawns spurious
  // `wrap_<session_id>` runs (e.g. `hkit route` calling `opencode models`).
  if (UTILITY.has(args[0] ?? "")) return run([REAL, ...args])
  // Gate 4: no harness.yaml upward -> fail open.
  if (!harnessUpward()) return run([REAL, ...args])
  // SPEC-H31:AC-5: per-worktree map + instruction merge before exec (no-op when disabled).
  await symbolMapSetup()
  // Otherwise: birth the agent inside a traceable `hkit run wrap` session with compact CLI output by default.
  if (process.env.HKIT_COMPACT === undefined) process.env.HKIT_COMPACT = "1"
  return run([HKIT, "run", "wrap", "--agent", "@AGENT_NAME@", "--", REAL, ...args])
}

await main()
