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
  const base = (env.CAVACO_LOCAL_BASE_URL ?? DEFAULT_LOCAL_BASE).trim().replace(/\/+$/, '')
  if (!goal) throw new Error('dogfood needs AH_GOAL')
  if (!/^local\/[A-Za-z0-9._:-]+$/.test(model)) throw new Error('dogfood needs AH_MODEL as local/<model>')
  if (!/^[1-9][0-9]?$/.test(turns)) throw new Error('AH_MAX_TURNS must be 1..99')
  if (!/^http:\/\/(127\.0\.0\.1|localhost)(:[0-9]{1,5})?(\/[A-Za-z0-9._/-]*)?$/.test(base)) {
    throw new Error('CAVACO_LOCAL_BASE_URL must be http on 127.0.0.1 or localhost')
  }
  const work = join(env.RUNNER_TEMP ?? '/tmp', 'ah-dogfood')
  const orchestrator = join(root, 'projects', 'orchestrator')
  const verify = (env.AH_VERIFY ?? '').trim()
  return [
    // Fail fast (seconds, not the goal's timeout) when the local LLM is not up.
    { name: 'llm-health', cmd: ['curl', '-sf', '--max-time', '5', `${base}/models`], cwd: root },
    { name: 'worktree', cmd: ['git', 'worktree', 'add', '--force', '--detach', work, 'HEAD'], cwd: root },
    { name: 'deps', cmd: ['mix', 'deps.get'], cwd: orchestrator },
    {
      name: 'dogfood',
      cmd: ['mix', 'workshop.goal', '--goal', goal, '--workdir', work, '--model', model, '--max-turns', turns,
        ...(verify ? ['--verify', verify] : [])],
      cwd: orchestrator,
    },
    { name: 'stage', cmd: ['git', '-C', work, 'add', '-A'], cwd: root, always: true },
    { name: 'numstat', cmd: ['git', '-C', work, 'diff', '--cached', '--numstat'], cwd: root, always: true },
    { name: 'patch', cmd: ['git', '-C', work, 'diff', '--cached', '--binary'], cwd: root, always: true },
    { name: 'cleanup', cmd: ['git', 'worktree', 'remove', '--force', work], cwd: root, always: true },
  ]
}

export const DEFAULT_LOCAL_BASE = 'http://127.0.0.1:8000/v1'

export type GoalState = {
  status?: string
  turn?: number
  verify_exit?: number | null
  metrics?: Record<string, unknown>
}

/**
 * Pure: the worker_result (schemas/worker_result.schema.json) of one dogfood run.
 * Everything comes from what the harness measured (goal.json, git numstat, exit
 * codes), never from what the model says about itself.
 */
export function buildWorkerResult(input: {
  taskId: string
  model: string
  branch: string
  goal: GoalState | null
  dogfoodExit: number | null
  numstat: string
  linesAfter: Record<string, number>
  verify: string
  llmHealthy?: boolean
}): Record<string, unknown> {
  const status = input.goal?.status
  const workerStatus =
    input.dogfoodExit === null ? 'FAILED'
      : status === 'complete' && input.dogfoodExit === 0 ? 'DONE'
        : status === 'incomplete' || status === 'running' ? 'PARTIAL'
          : 'FAILED'
  const files = input.numstat
    .split('\n')
    .map((line) => line.split('\t'))
    .filter((parts) => parts.length === 3 && parts[2] !== '')
    .map((parts) => parts[2])
  const isTest = (path: string) => /(^|\/)(test|tests)\//.test(path) || /_test\.(exs|rs|ts|py)$/.test(path)
  const m = input.goal?.metrics ?? {}
  const blockers: string[] = []
  if (input.llmHealthy === false) blockers.push('the local LLM did not answer on its /models endpoint')
  if (input.dogfoodExit === null) blockers.push('the goal loop did not run (an earlier step failed)')
  if (status === 'error') blockers.push('the goal loop stopped on repeated model errors')
  if (input.goal === null && input.dogfoodExit !== null) blockers.push('no goal.json was written')
  return {
    schema_version: 'worker_result/1',
    task_id: input.taskId,
    role: 'implementer',
    pool: 'bulk_coder',
    model_slug: input.model,
    status: workerStatus,
    branch: input.branch,
    commit_sha: null,
    files_changed: files.map((path) => ({ path, lines_after: input.linesAfter[path] ?? 0 })),
    tests_added: files.filter(isTest).length,
    commands: [
      { cmd: `mix workshop.goal --model ${input.model}`, exit_code: input.dogfoodExit ?? -1 },
      ...(input.verify && typeof input.goal?.verify_exit === 'number'
        ? [{ cmd: input.verify, exit_code: input.goal.verify_exit }] : []),
    ],
    summary: `goal ${status ?? 'missing'} after ${m.turns ?? 0} turn(s), ${m.total_tokens ?? 0} tokens, `
      + `${files.length} file(s) changed`,
    blockers,
  }
}

/** Pure: replaces the home directory so logs and artefacts never show it. */
export function scrubHome(text: string, home: string): string {
  return home && home !== '/' ? text.split(home).join('~') : text
}

type StepResult = { name: string; exit: number; seconds: number }

const PATCH_BEGIN = 'AH_PATCH_BEGIN'
const PATCH_END = 'AH_PATCH_END'

/** Lines of each changed file in the worktree (0 for a deleted file). */
function countLines(work: string, numstat: string): Record<string, number> {
  const counts: Record<string, number> = {}
  for (const line of numstat.split('\n')) {
    const path = line.split('\t')[2]
    if (!path) continue
    const file = join(work, path)
    counts[path] = existsSync(file) ? readFileSync(file, 'utf8').split('\n').length - 1 : 0
  }
  return counts
}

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
  const stdout: Record<string, string> = {}
  let linesAfter: Record<string, number> = {}
  let failed = false
  const goalState = join(env.RUNNER_TEMP ?? '/tmp', 'ah-dogfood', '.storage', 'goal.json')
  for (const step of steps) {
    if (failed && !step.always) continue
    if (step.name === 'cleanup') {
      if (existsSync(goalState)) writeFileSync(join(out, 'goal.json'), scrubHome(readFileSync(goalState, 'utf8'), home))
      linesAfter = countLines(join(env.RUNNER_TEMP ?? '/tmp', 'ah-dogfood'), stdout.numstat ?? '')
    }
    const started = Date.now()
    const run = spawnSync(step.cmd[0], step.cmd.slice(1), {
      cwd: step.cwd, env: childEnv, encoding: 'utf8', maxBuffer: 256 * 1024 * 1024,
    })
    const exit = run.error ? 127 : (run.status ?? 1)
    stdout[step.name] = run.stdout ?? ''
    const log = scrubHome(`${run.stdout ?? ''}${run.stderr ?? ''}${run.error ? String(run.error) : ''}`, home)
    writeFileSync(join(out, `${step.name}.log`), log)
    if (step.name !== 'patch') process.stdout.write(`--- ${step.name}: exit ${exit}\n${log.slice(-4000)}\n`)
    results.push({ name: step.name, exit, seconds: Math.round((Date.now() - started) / 100) / 10 })
    if (exit !== 0 && !step.always) failed = true
  }
  const sha = spawnSync('git', ['rev-parse', 'HEAD'], { cwd: root, encoding: 'utf8' }).stdout.trim()
  const result: Record<string, unknown> = { job, ok: !failed, sha, steps: results }
  if (job === 'dogfood') {
    const goal = existsSync(join(out, 'goal.json')) ? JSON.parse(readFileSync(join(out, 'goal.json'), 'utf8')) : null
    const dogfood = results.find((r) => r.name === 'dogfood')
    const worker = buildWorkerResult({
      taskId: env.AH_TASK_ID ?? env.AH_LABEL ?? 'dogfood',
      model: env.AH_MODEL ?? '',
      branch: env.AH_REF ?? sha,
      goal,
      dogfoodExit: dogfood ? dogfood.exit : null,
      numstat: stdout.numstat ?? '',
      linesAfter,
      verify: (env.AH_VERIFY ?? '').trim(),
      llmHealthy: results.find((r) => r.name === 'llm-health')?.exit === 0,
    })
    writeFileSync(join(out, 'worker_result.json'), `${JSON.stringify(worker, null, 2)}\n`)
    const patch = stdout.patch ?? ''
    writeFileSync(join(out, 'dogfood.patch'), patch)
    const metrics = (goal?.metrics ?? {}) as Record<string, unknown>
    Object.assign(result, {
      model: env.AH_MODEL,
      worker_status: worker.status,
      turns: metrics.turns ?? 0,
      wall_time_ms: (metrics.turn_ms as number[] | undefined)?.reduce((a, b) => a + b, 0) ?? 0,
      prompt_tokens: metrics.prompt_tokens ?? 0,
      completion_tokens: metrics.completion_tokens ?? 0,
      total_tokens: metrics.total_tokens ?? 0,
      patch_bytes: Buffer.byteLength(patch),
    })
    // The cloud reads job logs through the API but cannot download artifacts:
    // the worker_result and the patch go to the log, base64 between markers.
    console.log(`AH_WORKER_RESULT ${JSON.stringify(worker)}`)
    console.log(PATCH_BEGIN)
    console.log(Buffer.from(patch).toString('base64').replace(/(.{76})/g, '$1\n'))
    console.log(PATCH_END)
  }
  writeFileSync(join(out, 'result.json'), `${JSON.stringify(result, null, 2)}\n`)
  console.log(`AH_MAC_RESULT ${JSON.stringify(result)}`)
  process.exit(failed ? 1 : 0)
}

if (import.meta.main) main()
