// Pre-commit gate (< 1s target, GOV-004 §3.2):
// ruff format --check (on staged Python files) + ruff check + import_boundaries & harness contract + reflect.py check.
// When any staged path is under web/, also run `make web-check` (the tsc/biome/vitest gate). If the
// web dependencies are missing we skip that step but FAIL with an instructive message, never silently.
import { repoRoot, runStep, stagedPythonFiles, stagedWebFiles, venvPython, venvTool, webDepsPresent } from './lib.ts'

function main(): number {
  if (process.argv.includes('--help')) {
    console.log('Usage: node --experimental-strip-types harness/hooks/pre-commit.ts')
    return 0
  }

  const root = repoRoot()
  const py = venvPython(root)
  const ruff = venvTool(root, 'ruff')

  const staged = stagedPythonFiles(root)
  if (staged.length > 0) {
    const fmtRc = runStep('ruff format --check (staged)', ruff, ['format', '--check', ...staged], root)
    if (fmtRc !== 0) return fmtRc
  }

  const lintRc = runStep(
    'ruff check',
    ruff,
    ['check', 'src/', 'altpay/', 'common/', 'etl/', 'scripts/', 'harness/scripts/', 'tests/', 'harness/tests/'],
    root,
  )
  if (lintRc !== 0) return lintRc

  const testRc = runStep(
    'boundary + harness tests',
    py,
    [
      '-m',
      'pytest',
      '-q',
      '-p',
      'no:cacheprovider',
      'tests/contract/test_import_boundaries.py',
      'harness/tests/test_harness_contract.py',
    ],
    root,
  )
  if (testRc !== 0) return testRc

  const stagedWeb = stagedWebFiles(root)
  if (stagedWeb.length > 0) {
    if (!webDepsPresent(root)) {
      console.error(
        `[hooks] web-check skipped: web/node_modules is missing (${stagedWeb.length} staged web file(s)). ` +
          'Run `make web-install` first, then stage again.',
      )
      return 1
    }
    const webRc = runStep('web-check', 'make', ['web-check'], root)
    if (webRc !== 0) return webRc
  }

  return runStep('reflect check (strict)', py, ['harness/scripts/reflect.py', 'check', '--strict'], root)
}

process.exitCode = main()
