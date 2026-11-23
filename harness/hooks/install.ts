// Git hook shim installer (GOV-004 §3.2), invoked explicitly by `make harness-install`
// (never silently by mise: D3 — no silent install).
// Writes TypeScript git hook shims directly into git's hooksDir (never .githooks/*.sh) and validates the Orca plugin.
import { spawnSync } from 'node:child_process'
import { chmodSync, existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { gitOutput, repoRoot } from './lib.ts'

// The uninstall path in harness/harness.mk recognizes shims by this marker: it never removes a hook it did not write.
export const SHIM_MARKER = '// Managed by harness/hooks/install.ts (GOV-004: 100% TypeScript, zero .sh git hooks).'

/** Writes the shim only when its bytes change, so a repeated install is a true no-op. */
function installGitShim(hooksDir: string, hookName: string, tsRunnerRel: string): boolean {
  const target = resolve(hooksDir, hookName)
  const shim = [
    '#!/usr/bin/env -S node --experimental-strip-types',
    SHIM_MARKER,
    "import { spawnSync } from 'node:child_process'",
    "import { resolve } from 'node:path'",
    "const root = spawnSync('git', ['rev-parse', '--show-toplevel'], { encoding: 'utf8' }).stdout.trim()",
    `const res = spawnSync('node', ['--experimental-strip-types', resolve(root, '${tsRunnerRel}')], { stdio: 'inherit' })`,
    'process.exit(res.status ?? 1)',
    '',
  ].join('\n')
  if (existsSync(target) && readFileSync(target, 'utf8') === shim) return false
  writeFileSync(target, shim, 'utf8')
  chmodSync(target, 0o755)
  return true
}

function main(): number {
  if (process.argv.includes('--help')) {
    console.log('Usage: node --experimental-strip-types harness/hooks/install.ts [--check]')
    return 0
  }

  const root = repoRoot()
  const checkOnly = process.argv.includes('--check')

  const hooksDirRel = gitOutput(['rev-parse', '--git-path', 'hooks'], root)
  if (hooksDirRel && !checkOnly) {
    const hooksDir = resolve(root, hooksDirRel)
    mkdirSync(hooksDir, { recursive: true })
    const firstChanged = installGitShim(hooksDir, 'pre-commit', 'harness/hooks/pre-commit.ts')
    const secondChanged = installGitShim(hooksDir, 'pre-push', 'harness/hooks/pre-push.ts')
    if (firstChanged || secondChanged) {
      console.log(`[harness] git shims (TypeScript, pre-commit + pre-push) installed in ${hooksDir}`)
    }
  }

  // Validate the Orca plugin manifest when the orca CLI is present. Headless CI often has no
  // Orca binary; that is a note, not a hook-install failure.
  const probe = spawnSync('orca', ['plugin', 'validate', 'harness/hooks', '--json'], {
    cwd: root,
    encoding: 'utf8',
  })
  if (probe.error && (probe.error as NodeJS.ErrnoException).code === 'ENOENT') {
    console.log('[harness] note: orca CLI not found; skipping plugin validation')
    return 0
  }
  if (probe.error) {
    console.error(`[harness] orca plugin validate harness/hooks failed to launch: ${probe.error.message}`)
    return 1
  }
  if ((probe.status ?? 1) !== 0) {
    if (probe.stdout) console.error(probe.stdout.trim())
    if (probe.stderr) console.error(probe.stderr.trim())
    console.error('[harness] orca plugin validate harness/hooks failed')
    return probe.status ?? 1
  }
  console.log('[harness] orca plugin validate harness/hooks: ok')
  return 0
}

process.exitCode = main()
