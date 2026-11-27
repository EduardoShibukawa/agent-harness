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

import { existsSync, statSync } from "node:fs"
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

function harnessUpward(): boolean {
  let dir = process.cwd()
  for (let i = 0; i < 12 && dir !== "/"; i++) {
    if (existsSync(join(dir, "harness.yaml"))) return true
    dir = dirname(dir)
  }
  return false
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
  // Otherwise: birth the agent inside a traceable `hkit run wrap` session with compact CLI output by default.
  if (process.env.HKIT_COMPACT === undefined) process.env.HKIT_COMPACT = "1"
  return run([HKIT, "run", "wrap", "--agent", "@AGENT_NAME@", "--", REAL, ...args])
}

await main()
