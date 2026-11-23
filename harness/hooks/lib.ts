// Shared runner utilities for TypeScript lifecycle hooks (GOV-004 §3.2).
import { spawnSync } from 'node:child_process'
import { existsSync } from 'node:fs'
import { dirname, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

export function repoRoot(): string {
  // harness/hooks/lib.ts -> repo root is two directories up.
  return resolve(dirname(fileURLToPath(import.meta.url)), '..', '..')
}

export function venvPython(root: string): string {
  const candidate = resolve(root, '.venv', 'bin', 'python')
  return existsSync(candidate) ? candidate : 'python3'
}

export function venvTool(root: string, name: string): string {
  const candidate = resolve(root, '.venv', 'bin', name)
  return existsSync(candidate) ? candidate : name
}

export function runStep(label: string, cmd: string, args: readonly string[], cwd: string): number {
  console.log(`[hooks] ${label}: ${cmd} ${args.join(' ')}`)
  const res = spawnSync(cmd, [...args], { cwd, stdio: 'inherit', encoding: 'utf8' })
  if (res.error) {
    console.error(`[hooks] ${label} failed to launch: ${res.error.message}`)
    return 1
  }
  return res.status ?? 1
}

export function gitOutput(args: readonly string[], cwd: string): string {
  const res = spawnSync('git', [...args], { cwd, encoding: 'utf8' })
  if (res.status !== 0) return ''
  return (res.stdout ?? '').trim()
}

export function stagedPythonFiles(root: string): string[] {
  const out = gitOutput(['diff', '--cached', '--name-only', '--diff-filter=ACMR'], root)
  if (!out) return []
  return out
    .split('\n')
    .map((s) => s.trim())
    .filter((s) => s.endsWith('.py') && existsSync(resolve(root, s)))
}

// Any staged path under web/ (including deletions) triggers the web gate in pre-commit.
export function stagedWebFiles(root: string): string[] {
  const out = gitOutput(['diff', '--cached', '--name-only', '--diff-filter=ACMRD'], root)
  if (!out) return []
  return out
    .split('\n')
    .map((s) => s.trim())
    .filter((s) => s.startsWith('web/'))
}

// `make web-install` stamps node_modules/.modules.yaml after a frozen install.
export function webDepsPresent(root: string): boolean {
  return existsSync(resolve(root, 'web', 'node_modules', '.modules.yaml'))
}
