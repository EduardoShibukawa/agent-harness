// Pre-push gate (GOV-004 §3.2):
// make typecheck (pyright) + make test + make web-check + python harness/scripts/verify.py --fast +
// orca plugin test harness/hooks. web-check always runs here (unlike pre-commit, which is path-scoped).
import { repoRoot, runStep, venvPython } from './lib.ts'

function main(): number {
  if (process.argv.includes('--help')) {
    console.log('Usage: node --experimental-strip-types harness/hooks/pre-push.ts')
    return 0
  }

  const root = repoRoot()
  const py = venvPython(root)

  const steps: readonly [string, string, readonly string[]][] = [
    ['typecheck', 'make', ['typecheck']],
    ['unit/integration tests', 'make', ['test']],
    ['web-check (tsc + biome + vitest)', 'make', ['web-check']],
    ['verify --fast (Node DOM + web vitest)', py, ['harness/scripts/verify.py', '--fast']],
    ['tooling tests (harness)', 'make', ['test-tooling']],
    [
      'delivery + OTel contracts (offline)',
      py,
      [
        '-m',
        'pytest',
        '-q',
        '-p',
        'no:cacheprovider',
        'tests/test_container_contracts.py',
        'tests/test_deploy_manifests.py',
        'tests/test_tracing.py',
        'tests/integration/test_etl_stages.py',
      ],
    ],
    ['orca plugin test harness/hooks', 'orca', ['plugin', 'test', 'harness/hooks']],
  ]

  for (const [label, cmd, args] of steps) {
    const rc = runStep(label, cmd, args, root)
    if (rc !== 0) return rc
  }
  return 0
}

process.exitCode = main()
