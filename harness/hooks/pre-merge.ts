// Pre-merge autonomous gate (GOV-004 §3.2):
// make test-all + make test-evals + make test-tooling (harness) + make web-check + make web-build +
// make web-e2e-gate (@shell smoke against a self-started server) + 200-customer invariants + hypothesis.stateful
// state machines + EN/PT metamorphic parity + python harness/scripts/verify.py --browser.
// Opt-in `--with-preprod` (SPEC-006 §5) then runs scripts/verify_preprod.py against a live split-mode
// preprod + Jaeger (PREPROD_BASE_URL / PREPROD_JAEGER_URL); without it the gate stays offline-safe.
import { repoRoot, runStep, venvPython } from './lib.ts'

const PREPROD_EVIDENCE = '.storage/preprod/verify-preprod.json'

function main(): number {
  if (process.argv.includes('--help')) {
    console.log('Usage: node --experimental-strip-types harness/hooks/pre-merge.ts [--skip-browser] [--with-preprod]')
    console.log('  --skip-browser  skip python harness/scripts/verify.py --browser')
    console.log(
      '  --with-preprod  also run scripts/verify_preprod.py (live preprod + Jaeger trace gates ATR-T01..T04; ' +
        `uses PREPROD_BASE_URL / PREPROD_JAEGER_URL, writes ${PREPROD_EVIDENCE})`,
    )
    return 0
  }

  const root = repoRoot()
  const py = venvPython(root)
  const skipBrowser = process.argv.includes('--skip-browser')
  const withPreprod = process.argv.includes('--with-preprod')

  const steps: [string, string, readonly string[]][] = [
    ['lint', 'make', ['lint']],
    ['typecheck', 'make', ['typecheck']],
    ['make test-all', 'make', ['test-all']],
    ['make test-evals', 'make', ['test-evals']],
    ['make test-tooling', 'make', ['test-tooling']],
    ['web-check (tsc + biome + vitest)', 'make', ['web-check']],
    ['web-build', 'make', ['web-build']],
    ['web e2e (@shell smoke)', 'make', ['web-e2e-gate']],
    [
      'invariants + state machines + EN/PT parity',
      py,
      [
        '-m',
        'pytest',
        '-q',
        '-p',
        'no:cacheprovider',
        'tests/property/test_all_customers_invariants.py',
        'tests/property/test_state_machines.py',
        'tests/unit/test_routing.py',
      ],
    ],
  ]

  if (!skipBrowser) {
    steps.push(['verify --browser', py, ['harness/scripts/verify.py', '--browser']])
  }

  if (withPreprod) {
    steps.push(['verify-preprod (live traces)', py, ['scripts/verify_preprod.py', '--json-out', PREPROD_EVIDENCE, '--record-failure']])
  }

  for (const [label, cmd, args] of steps) {
    const rc = runStep(label, cmd, args, root)
    if (rc !== 0) return rc
  }
  return 0
}

process.exitCode = main()
