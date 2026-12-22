// agent-harness jobs on the owner's Mac (self-hosted runner, label llmh-gpu).
// Usage: bun scripts/mac_runner_job.ts <verify|doctor|dogfood> <out_dir> [--plan]
//
// Called by the `agent-harness (Mac)` workflow of llm-homelab (the only repo the
// runner is registered to), already under the GPU lock and after the machine-state
// check. This script never starts or stops an LLM server: for dogfood the workflow
// passes the base URL of the one that is up (CAVACO_LOCAL_BASE_URL, loopback only).
//
// It writes one log per step and result.json to <out_dir> with $HOME replaced by
// "~", and prints one `AH_MAC_RESULT {json}` line. `--plan` prints the steps as JSON
// and runs nothing. Flow and rules: intents/EXECUTOR.md.

import { spawnSync } from 'node:child_process'
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { homedir } from 'node:os'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'

export type Job = 'verify' | 'doctor' | 'dogfood'
export type Step = { name: string; cmd: string[]; cwd: string; always?: boolean }
export type Env = Record<string, string | undefined>

export const JOBS: Job[] = ['verify', 'doctor', 'dogfood']

/** Pure: the steps of one job. Throws on a missing or malformed input. */
export function planJob(job: string, root: string, env: Env): Step[] {
  if (!JOBS.includes(job as Job)) throw new Error(`unknown job "${job}" (one of ${JOBS.join(', ')})`)
  const target = env.CARGO_TARGET_DIR ?? join(env.HOME ?? '~', '.cache', 'ah-mac-runner', 'target')
  const hkit = join(target, 'release', 'hkit')
  const build: Step = { name: 'build-hkit', cmd: ['cargo', 'build', '--release', '-p', 'hkit-cli'], cwd: root }
  if (job === 'verify') {
    return [build, { name: 'verify', cmd: [hkit, 'verify', '--diff', '--ratchet', '--layer', 'all', '--repo', '.'], cwd: root }]
  }
  if (job === 'doctor') return [build, { name: 'doctor', cmd: [hkit, 'doctor', '--repo', '.'], cwd: root }]

  const goal = (env.AH_GOAL ?? '').trim()
  const model = (env.AH_MODEL ?? '').trim()
  const turns = (env.AH_MAX_TURNS ?? '5').trim()
  if (!goal) throw new Error('dogfood needs AH_GOAL')
  if (!/^local\/[A-Za-z0-9._:-]+$/.test(model)) throw new Error('dogfood needs AH_MODEL as local/<model>')
  if (!/^[1-9][0-9]?$/.test(turns)) throw new Error('AH_MAX_TURNS must be 1..99')
  const work = join(env.RUNNER_TEMP ?? '/tmp', 'ah-dogfood')
  const orchestrator = join(root, 'projects', 'orchestrator')
  const verify = (env.AH_VERIFY ?? '').trim()
  return [
    { name: 'worktree', cmd: ['git', 'worktree', 'add', '--force', '--detach', work, 'HEAD'], cwd: root },
    { name: 'deps', cmd: ['mix', 'deps.get'], cwd: orchestrator },
    {
      name: 'dogfood',
      cmd: ['mix', 'workshop.goal', '--goal', goal, '--workdir', work, '--model', model, '--max-turns', turns,
        ...(verify ? ['--verify', verify] : [])],
      cwd: orchestrator,
    },
    { name: 'diff', cmd: ['git', '-C', work, 'diff', '--stat', '--patch'], cwd: root, always: true },
    { name: 'cleanup', cmd: ['git', 'worktree', 'remove', '--force', work], cwd: root, always: true },
  ]
}

/** Pure: replaces the home directory so logs and artefacts never show it. */
export function scrubHome(text: string, home: string): string {
  return home && home !== '/' ? text.split(home).join('~') : text
}

type StepResult = { name: string; exit: number; seconds: number }

function main(): void {
  const [job, outArg, ...rest] = process.argv.slice(2)
  if (!job || !outArg) {
    console.error('usage: mac_runner_job.ts <verify|doctor|dogfood> <out_dir> [--plan]')
    process.exit(2)
  }
  const root = resolve(dirname(fileURLToPath(import.meta.url)), '..')
  const home = homedir()
  const env: Env = { ...process.env }
  let steps: Step[]
  try {
    steps = planJob(job, root, env)
  } catch (err) {
    console.error(`mac_runner_job: ${(err as Error).message}`)
    process.exit(2)
  }
  if (rest.includes('--plan')) {
    console.log(JSON.stringify(steps.map((s) => ({ ...s, cwd: scrubHome(s.cwd, home) })), null, 2))
    return
  }

  const out = resolve(outArg)
  mkdirSync(out, { recursive: true })
  // Never install toolchains on the owner's Mac from a job: fail if one is missing.
  const childEnv = { ...process.env, MISE_EXEC_AUTO_INSTALL: 'false', MIX_ENV: process.env.MIX_ENV ?? 'dev' }
  const results: StepResult[] = []
  let failed = false
  const goalState = join(env.RUNNER_TEMP ?? '/tmp', 'ah-dogfood', '.storage', 'goal.json')
  for (const step of steps) {
    if (failed && !step.always) continue
    if (step.name === 'cleanup' && existsSync(goalState)) {
      writeFileSync(join(out, 'goal.json'), scrubHome(readFileSync(goalState, 'utf8'), home))
    }
    const started = Date.now()
    const run = spawnSync(step.cmd[0], step.cmd.slice(1), {
      cwd: step.cwd, env: childEnv, encoding: 'utf8', maxBuffer: 256 * 1024 * 1024,
    })
    const exit = run.error ? 127 : (run.status ?? 1)
    const log = scrubHome(`${run.stdout ?? ''}${run.stderr ?? ''}${run.error ? String(run.error) : ''}`, home)
    writeFileSync(join(out, `${step.name}.log`), log)
    process.stdout.write(`--- ${step.name}: exit ${exit}\n${log.slice(-4000)}\n`)
    results.push({ name: step.name, exit, seconds: Math.round((Date.now() - started) / 100) / 10 })
    if (exit !== 0 && !step.always) failed = true
  }
  const sha = spawnSync('git', ['rev-parse', 'HEAD'], { cwd: root, encoding: 'utf8' }).stdout.trim()
  const result = { job, ok: !failed, sha, model: job === 'dogfood' ? env.AH_MODEL : undefined, steps: results }
  writeFileSync(join(out, 'result.json'), `${JSON.stringify(result, null, 2)}\n`)
  console.log(`AH_MAC_RESULT ${JSON.stringify(result)}`)
  process.exit(failed ? 1 : 0)
}

if (import.meta.main) main()
