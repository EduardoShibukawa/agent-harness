// Start an OpenTelemetry Collector sidecar bound to one worktree/run pair.
// Usage: node --experimental-strip-types scripts/start_otelcol.ts <worktree> <run_id> [--dry-run]
//
// Renders harness/otelcol/config.yaml (versioned template) into
// .storage/harness/otelcol/config.<worktree>.<run_id>.yaml and execs
// otelcol-contrib. Requires `otelcol-contrib` on PATH (override with
// OTELCOL_BIN). The collector is optional: hkit writes trace.otlp.json
// itself; the sidecar only forwards spans to a live backend (Jaeger).

import { spawnSync } from 'node:child_process'
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

const [worktree, runId, ...rest] = process.argv.slice(2)
const dryRun = rest.includes('--dry-run')

if (!worktree || !runId) {
  console.error('usage: start_otelcol.ts <worktree> <run_id> [--dry-run]')
  process.exit(2)
}

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
const template = join(root, 'harness', 'otelcol', 'config.yaml')
const storage = join(root, '.storage', 'harness')
const runRoot = join(storage, 'runs', runId)
const configDir = join(storage, 'otelcol')
const resolved = join(configDir, `config.${worktree}.${runId}.yaml`)

if (!existsSync(template)) {
  console.error(`otelcol: template not found: ${template}`)
  process.exit(1)
}

mkdirSync(runRoot, { recursive: true })
mkdirSync(configDir, { recursive: true })

const jaegerEndpoint = process.env.OTELCOL_JAEGER_ENDPOINT ?? 'localhost:4317'
const rendered = readFileSync(template, 'utf8')
  .replaceAll('${RUN_ROOT}', runRoot)
  .replaceAll('${WORKTREE}', worktree)
  .replaceAll('endpoint: localhost:4317', `endpoint: ${jaegerEndpoint}`)
writeFileSync(resolved, rendered)

if (dryRun) {
  console.log(resolved)
  process.stdout.write(rendered)
  process.exit(0)
}

const bin = process.env.OTELCOL_BIN ?? 'otelcol-contrib'
const probe = spawnSync(bin, ['--version'], { stdio: 'ignore' })
if (probe.error) {
  console.error(`otelcol: '${bin}' not found on PATH (install otelcol-contrib or set OTELCOL_BIN)`)
  console.error(`rendered config kept at: ${resolved}`)
  process.exit(127)
}

console.log(`otelcol: worktree=${worktree} run=${runId} config=${resolved}`)
const child = spawnSync(bin, ['--config', resolved], { stdio: 'inherit' })
process.exit(child.status ?? 1)
