// Agent turn / tool lifecycle hook (GOV-004 §3.2).
// Reads JSON from stdin (PreToolUse / PostToolUse / Stop) and emits a single pure-JSON decision on stdout.
import { spawnSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { repoRoot, venvPython } from './lib.ts'
import { checkAgentTool, checkFileMutation, extractTargetPath } from './src/rules.ts'

type HookPayload = {
  event?: string
  hook_event_name?: string
  tool_name?: string
  tool?: string
  tool_input?: unknown
  input?: unknown
  file_path?: string
  path?: string
}

type StepResult = { status: number; detail: string; timedOut: boolean }

function runQuietStep(
  cmd: string,
  args: readonly string[],
  cwd: string,
  timeoutMs = 15_000,
): StepResult {
  const res = spawnSync(cmd, [...args], {
    cwd,
    stdio: ['ignore', 'pipe', 'pipe'],
    encoding: 'utf8',
    timeout: timeoutMs,
  })
  const combined = [res.stdout, res.stderr].filter(Boolean).join('\n').trim()
  const errno = res.error as NodeJS.ErrnoException | undefined
  // A killed child (budget or signal) is a hard stop, never a silent pass: the caller must fail
  // closed with an explicit timeout reason (GOV-004 §3.2).
  const timedOut = Boolean(
    errno?.code === 'ETIMEDOUT' || res.signal === 'SIGTERM' || res.signal === 'SIGKILL',
  )
  if (timedOut) {
    return {
      status: 1,
      detail: [`timed out after ${timeoutMs}ms`, combined].filter(Boolean).join('\n'),
      timedOut,
    }
  }
  if (errno) {
    return { status: 1, detail: errno.message, timedOut: false }
  }
  return { status: res.status ?? 1, detail: combined, timedOut: false }
}

type PostToolCheck = { python: string; args: string[]; reason: string; timeoutMs: number }

/**
 * Fast, offline, path-tailored PostToolUse gate (GOV-004 §3.2, < 15 s):
 * - Python edits      -> AST import boundaries (vendor/product isolation)
 * - UI edits          -> CSS contract + no-CDN contract (tokens only, no third-party assets)
 * - container edits   -> Dockerfile / compose delivery contract
 * - deploy manifests  -> offline deploy manifest contract
 */
function postToolUseCheck(root: string, filePath?: string): PostToolCheck | null {
  const python = venvPython(root)
  // `python` is the spawn command; args must not repeat the interpreter.
  const base = ['-m', 'pytest', '-q', '-p', 'no:cacheprovider']
  const importBoundaries = [
    ...base,
    'tests/contract/test_import_boundaries.py',
  ]
  if (!filePath) {
    return null
  }

  const normalized = filePath.replaceAll('\\', '/')
  const rootNorm = root.replaceAll('\\', '/')
  const inRepo = normalized.startsWith(rootNorm) || !normalized.startsWith('/')
  if (!inRepo) {
    return null
  }
  const repoRelative = normalized.replace(`${rootNorm}/`, '').replace(/^\.\//, '')

  if (repoRelative.endsWith('.py')) {
    return {
      python,
      args: importBoundaries,
      reason: 'AST import boundary check failed after edit',
      timeoutMs: 10_000,
    }
  }
  if (repoRelative.includes('src/copilot/ui/') && /\.(?:js|css|html)$/.test(repoRelative)) {
    return {
      python,
      args: [...base, 'tests/ui/test_ui_css_contract.py', 'tests/contract/test_ui_no_cdn.py'],
      reason: 'UI CSS/no-CDN contract failed after edit',
      timeoutMs: 15_000,
    }
  }
  if (repoRelative === 'Dockerfile' || repoRelative === '.dockerignore') {
    return {
      python,
      args: [...base, 'tests/test_container_contracts.py'],
      reason: 'container delivery contract failed after edit',
      timeoutMs: 15_000,
    }
  }
  if (repoRelative.startsWith('deploy/') && /\.(?:yaml|yml)$/.test(repoRelative)) {
    return {
      python,
      args: [...base, 'tests/test_deploy_manifests.py'],
      reason: 'deploy manifest contract failed after edit',
      timeoutMs: 15_000,
    }
  }
  return null
}

function main(): number {
  if (process.argv.includes('--help')) {
    console.log('Usage: node --experimental-strip-types harness/hooks/agent-hook.ts < hook_event.json')
    return 0
  }

  const root = repoRoot()
  const raw = readFileSync(0, 'utf8').trim()
  let payload: HookPayload = {}
  if (raw) {
    try {
      payload = JSON.parse(raw) as HookPayload
    } catch (err) {
      const reason = `Invalid JSON on stdin: ${(err as Error).message}`
      console.error(reason)
      console.log(JSON.stringify({ decision: 'deny', reason }))
      return 2
    }
  }

  const eventName = payload.hook_event_name ?? payload.event ?? 'PreToolUse'
  const toolName = payload.tool_name ?? payload.tool ?? ''
  const toolInput = payload.tool_input ?? payload.input ?? {}
  const filePath = payload.file_path ?? payload.path ?? extractTargetPath(toolInput) ?? undefined

  if (eventName === 'PreToolUse') {
    const decision = toolName
      ? checkAgentTool(toolName, toolInput, root)
      : filePath
        ? checkFileMutation(filePath, root)
        : { allow: true as const }
    if (!decision.allow) {
      console.error(decision.reason)
      console.log(JSON.stringify({ decision: 'deny', reason: decision.reason }))
      return 2
    }
    console.log(JSON.stringify({ decision: 'allow' }))
    return 0
  }

  if (eventName === 'PostToolUse') {
    const check = postToolUseCheck(root, filePath)
    if (check) {
      const res = runQuietStep(check.python, check.args, root, check.timeoutMs)
      if (res.timedOut) {
        // Fail closed: a gate that could not finish is not a pass.
        const reason = `${check.reason} (timed out after ${check.timeoutMs}ms)`
        if (res.detail) console.error(res.detail)
        console.log(JSON.stringify({ decision: 'deny', reason }))
        return 2
      }
      if (res.status !== 0) {
        const reason = check.reason
        if (res.detail) console.error(res.detail)
        console.log(JSON.stringify({ decision: 'deny', reason }))
        return 2
      }
    }
    console.log(JSON.stringify({ decision: 'allow', warnings: [] }))
    return 0
  }

  // Stop / default event: run the strict feedback-ledger gate.
  const py = venvPython(root)
  const res = runQuietStep(py, ['harness/scripts/reflect.py', 'check', '--strict'], root, 10_000)
  if (res.timedOut) {
    // Fail closed: the ledger gate did not finish, so the turn is not verified.
    const reason = 'feedback_ledger hotspot gate (timed out after 10000ms)'
    if (res.detail) console.error(res.detail)
    console.log(JSON.stringify({ decision: 'deny', reason }))
    return 2
  }
  if (res.status !== 0) {
    const reason = 'feedback_ledger hotspot gate failed'
    if (res.detail) console.error(res.detail)
    console.log(JSON.stringify({ decision: 'deny', reason }))
    return 2
  }
  console.log(JSON.stringify({ decision: 'allow' }))
  return 0
}

process.exitCode = main()
