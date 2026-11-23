// Orca trusted-worker hook plugin (GOV-004 §3.2).
// Enforces ATR-D01 (read-only data/), trigger/hook integrity, and N >= 3 hotspot blocks in < 200ms.
// Scoped to alti repositories so unrelated Orca workspaces are never blocked.
import { dirname, isAbsolute, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import type { OrcaWorkerApi } from 'orca/worker'
import {
  checkAgentTool,
  checkCommandText,
  checkFileMutation,
  checkPromptText,
  extractTargetPath,
  findAltiRepoRoot,
  isAltiRepo,
} from './rules'

export type WorkerOptions = {
  repoRoot?: string
}

type WorkspaceScope =
  | { kind: 'alti'; repoRoot: string }
  | { kind: 'other' }
  | { kind: 'unknown'; fallbackRoot: string }

type WorkspaceEntry = {
  id: string
  path: string
  isAlti: boolean
}

const CACHE_TTL_MS = 5_000

function defaultFallbackRoot(): string {
  try {
    const here = dirname(fileURLToPath(import.meta.url))
    const found = findAltiRepoRoot(here)
    if (found) return found
  } catch {
    // ignore
  }
  return findAltiRepoRoot(process.cwd()) ?? process.cwd()
}

export function registerHooks(orca: OrcaWorkerApi, options: WorkerOptions = {}): void {
  const fallbackRoot = options.repoRoot ?? defaultFallbackRoot()
  const workspacesById = new Map<string, WorkspaceEntry>()
  let lastRefreshMs = 0

  async function refreshWorkspaces(force = false): Promise<void> {
    if (!force && Date.now() - lastRefreshMs < CACHE_TTL_MS && workspacesById.size > 0) return
    if (!orca.host?.has('workspace.list')) return
    try {
      const res = await orca.host.call('workspace.list')
      workspacesById.clear()
      for (const ws of res.workspaces ?? []) {
        if (ws.id && ws.path) {
          workspacesById.set(ws.id, { id: ws.id, path: ws.path, isAlti: isAltiRepo(ws.path) })
        }
      }
      lastRefreshMs = Date.now()
    } catch {
      // Host unavailable or capability not granted in tests; fall back gracefully.
    }
  }

  async function resolveScope(hints: {
    workspaceId?: string | null
    terminalId?: string | null
    filePath?: string | null
  }): Promise<WorkspaceScope> {
    if (options.repoRoot) {
      return isAltiRepo(options.repoRoot)
        ? { kind: 'alti', repoRoot: options.repoRoot }
        : { kind: 'other' }
    }

    if (hints.workspaceId) {
      await refreshWorkspaces()
      const ws = workspacesById.get(hints.workspaceId)
      if (ws) {
        return ws.isAlti ? { kind: 'alti', repoRoot: ws.path } : { kind: 'other' }
      }
    }

    if (hints.filePath && isAbsolute(hints.filePath)) {
      const found = findAltiRepoRoot(hints.filePath)
      return found ? { kind: 'alti', repoRoot: found } : { kind: 'other' }
    }

    if (hints.terminalId && orca.host?.has('workspace.readContext')) {
      try {
        const ctx = await orca.host.call('workspace.readContext')
        if (ctx?.workspaceId && ctx.terminals?.some((t) => t.id === hints.terminalId)) {
          await refreshWorkspaces(true)
          const ws = workspacesById.get(ctx.workspaceId)
          if (ws) {
            return ws.isAlti ? { kind: 'alti', repoRoot: ws.path } : { kind: 'other' }
          }
          // The host may be headless, truncated, or missing this workspace from `workspace.list`.
          // Prefer the context's own root when it exposes one; otherwise treat it as unrelated
          // rather than falling back to this checkout and denying commands in another repo.
          const ctxPath = typeof ctx.path === 'string' ? ctx.path : null
          if (ctxPath) {
            return isAltiRepo(ctxPath) ? { kind: 'alti', repoRoot: ctxPath } : { kind: 'other' }
          }
          return { kind: 'other' }
        }
      } catch {
        // ignore
      }
    }

    return { kind: 'unknown', fallbackRoot }
  }

  orca.hooks.on('terminal.send', async (event) => {
    const scope = await resolveScope({ terminalId: event.terminalId })
    if (scope.kind === 'other') return undefined
    const decision = checkCommandText(event.text)
    if (!decision.allow) {
      orca.log(`denied terminal.send (${event.terminalId}): ${decision.reason}`)
      return { deny: decision.reason }
    }
    return undefined
  })

  orca.hooks.on('agent.tool.before', async (event) => {
    const targetPath = extractTargetPath(event.input)
    const scope = await resolveScope({
      workspaceId: event.workspaceId,
      terminalId: event.terminalId,
      filePath: targetPath,
    })
    if (scope.kind === 'other') return undefined
    const activeRoot = scope.kind === 'alti' ? scope.repoRoot : scope.fallbackRoot
    const decision = checkAgentTool(event.tool, event.input, activeRoot)
    if (!decision.allow) {
      orca.log(`denied agent.tool.before (${event.agent}:${event.tool}): ${decision.reason}`)
      return { deny: decision.reason }
    }
    return undefined
  })

  orca.hooks.on('editor.save.before', async (event) => {
    const scope = await resolveScope({
      workspaceId: event.workspaceId,
      filePath: event.path,
    })
    if (scope.kind === 'other') return undefined
    const activeRoot = scope.kind === 'alti' ? scope.repoRoot : scope.fallbackRoot
    const decision = checkFileMutation(event.path, activeRoot)
    if (!decision.allow) {
      orca.log(`denied editor.save.before (${event.path}): ${decision.reason}`)
      return { deny: decision.reason }
    }
    return undefined
  })

  orca.hooks.on('agent.prompt.before', async (event) => {
    const scope = await resolveScope({ terminalId: event.terminalId })
    if (scope.kind === 'other') return undefined
    const decision = checkPromptText(event.prompt)
    if (!decision.allow) {
      orca.log(`denied agent.prompt.before: ${decision.reason}`)
      return { deny: decision.reason }
    }
    return undefined
  })

  orca.hooks.on('workspace.create.after', (event) => {
    const isAlti = isAltiRepo(event.path)
    workspacesById.set(event.workspaceId, { id: event.workspaceId, path: event.path, isAlti })
    if (isAlti) {
      orca.log(`alti workspace created: ${event.branch} (${resolve(event.path)}) — run make harness-install`)
    }
  })
}

export default function activate(orca: OrcaWorkerApi): void {
  registerHooks(orca)
}
