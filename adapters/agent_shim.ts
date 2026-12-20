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
// SPEC-H42 OS layer: every path above then goes through osWrap(), which
// prefixes `sandbox-exec -p <hkit bronze-profile>` (independent of the gates).
// HKIT_OS_BRONZE=off, a missing sandbox-exec/hkit, non-darwin or a profile
// error run unwrapped (stderr HG-BRONZE-OS-OFF / HG-BRONZE-OS-UNAVAILABLE);
// an already-sandboxed parent (probe exit 71) runs unwrapped, silently.
// Codex is wrapped too, with its inner sandbox off (-c sandbox_mode=...).
// Install contract: the real binary lives at @REAL_PATH@.
// The installer rewrites the shebang to a resolved bun path: `env bun` resolves
// to a mise shim that fails outside a mise-pinned cwd, which would break the
// fail-open contract. Override with HKIT_BUN_BIN at install time.

import { existsSync, readFileSync, statSync, realpathSync } from "node:fs"
import { delimiter, dirname, join, resolve, sep } from "node:path"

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

function safeReal(p: string): string {
  try {
    return realpathSync(p)
  } catch {
    return resolve(p)
  }
}

function dropForeignVenv(
  env: Record<string, string | undefined>,
  cwd: string,
  topLevel: (cwd: string) => string | null,
): string | null {
  try {
    const rawVenv = env.VIRTUAL_ENV
    if (!rawVenv || rawVenv === "" || env.HKIT_KEEP_VENV === "1") {
      return null
    }
    const root = safeReal(topLevel(cwd) ?? cwd)
    const venv = safeReal(rawVenv)
    const venvBin = join(rawVenv, "bin")
    const isInside = venv === root || venv.startsWith(root + sep)
    if (isInside) {
      return null
    }
    delete env.VIRTUAL_ENV
    delete env.VIRTUAL_ENV_PROMPT
    if (env.PATH) {
      const entries = env.PATH.split(delimiter)
      const realVenvBin = safeReal(venvBin)
      const kept = entries
        .map((e) => e.replace(/[/\\]+$/, ""))
        .filter((e) => safeReal(e) !== realVenvBin && e !== venvBin)
      env.PATH = kept.join(delimiter)
    }
    console.error(`hkit: dropped foreign VIRTUAL_ENV=${rawVenv}`)
    return rawVenv
  } catch {
    return null
  }
}

function harnessPathUpward(): string | null {
  let dir = process.cwd()
  for (let i = 0; i < 12 && dir !== "/"; i++) {
    for (const rel of [".harness/config.yaml", "harness.yaml"]) {
      const candidate = join(dir, rel)
      if (existsSync(candidate)) return candidate
    }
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

function osWrap(cmd: string[]): string[] {
  const SBX = "/usr/bin/sandbox-exec"
  const off = (line: string) => (console.error(line), cmd)
  if (process.env.HKIT_OS_BRONZE === "off") {
    return off("HG-BRONZE-OS-OFF: HKIT_OS_BRONZE=off, running without the Bronze OS profile")
  }
  const unavailable = (why: string) => off(`HG-BRONZE-OS-UNAVAILABLE: ${why}`)
  if (process.platform !== "darwin") return unavailable("not darwin")
  if (!isExecutable(SBX)) return unavailable("sandbox-exec missing")
  if (!isExecutable(HKIT)) return unavailable("hkit missing")
  const quiet = { stdin: "ignore", stdout: "pipe", stderr: "pipe" } as const
  const probe = Bun.spawnSync(
    [SBX, "-p", '(version 1)(allow default)(deny file-write* (literal "/private/var/empty/hkit-nested-probe"))', "/usr/bin/true"],
    quiet,
  )
  if (probe.exitCode === 71) return cmd // nested: the outer profile already binds the tree
  if (probe.exitCode !== 0) return unavailable(`nested probe exit ${probe.exitCode}`)
  const prof = Bun.spawnSync([HKIT, "bronze-profile"], quiet)
  const profile = prof.stdout.toString()
  if (prof.exitCode !== 0 || !profile.trim()) {
    return unavailable(prof.stderr.toString().trim() || `hkit bronze-profile exit ${prof.exitCode}`)
  }
  // Codex: its own sandbox cannot nest under the profile; real binary args only.
  if ("@AGENT_NAME@" === "codex") {
    const at = cmd.indexOf(REAL)
    cmd = [...cmd.slice(0, at + 1), "-c", 'sandbox_mode="danger-full-access"', ...cmd.slice(at + 1)]
  }
  return [SBX, "-p", profile, ...cmd]
}

async function run(plain: string[]): Promise<never> {
  const cmd = osWrap(plain)
  const proc = Bun.spawn(cmd, { stdio: ["inherit", "inherit", "inherit"], env: process.env })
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

function topLevel(cwd: string): string | null {
  try {
    const proc = Bun.spawnSync(["git", "rev-parse", "--show-toplevel"], {
      cwd,
      stdio: ["ignore", "pipe", "ignore"] as const,
    })
    if (proc.exitCode !== 0) return null
    return proc.stdout.toString().trim() || null
  } catch {
    return null
  }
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
  // SPEC-H48: drop foreign VIRTUAL_ENV before any agent session path.
  dropForeignVenv(process.env, process.cwd(), topLevel)
  // Gate 4: no harness.yaml upward -> fail open.
  if (!harnessUpward()) return run([REAL, ...args])
  // SPEC-H31:AC-5: per-worktree map + instruction merge before exec (no-op when disabled).
  await symbolMapSetup()
  // Otherwise: birth the agent inside a traceable `hkit run wrap` session with compact CLI output by default.
  if (process.env.HKIT_COMPACT === undefined) process.env.HKIT_COMPACT = "1"
  return run([HKIT, "run", "wrap", "--agent", "@AGENT_NAME@", "--", REAL, ...args])
}

if (import.meta.main) {
  await main()
}

export { dropForeignVenv, safeReal, topLevel }
