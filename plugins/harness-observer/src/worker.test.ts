// Runs src/worker.ts's activate(orca) with the orca object Orca passes, over a mock host.
import { assert, mockHost, mountWorker, test } from 'orca/testing'
import * as main from './worker'
import * as fs from 'fs'
import * as path from 'path'
import * as os from 'os'
import { HookEvent } from './protocol'

function createTempEventsFile(events: HookEvent[]): string {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'harness-observer-test-'))
  const eventsDir = path.join(dir, '.storage', 'harness')
  fs.mkdirSync(eventsDir, { recursive: true })
  const filePath = path.join(eventsDir, 'hook_events.jsonl')
  const content = events.map(e => JSON.stringify(e)).join('\n') + '\n'
  fs.writeFileSync(filePath, content)
  return dir
}

test('gets historical events from file', async () => {
  const events: HookEvent[] = [
    {
      timestamp_utc: new Date().toISOString(),
      phase: 'pre',
      tool_name: 'write_file',
      target_path: 'data/bronze.csv',
      decision: 'deny',
      rule_id: 'HG-BRONZE-READONLY',
      reason: 'blocked',
      remediation: 'Use worktree',
      host: 'standard',
      repo_root: '/test',
      payload_preview: null
    },
    {
      timestamp_utc: new Date(Date.now() + 1000).toISOString(),
      phase: 'post',
      tool_name: 'read_file',
      target_path: 'src/main.rs',
      decision: 'allow',
      rule_id: 'HG-PRE-OK',
      reason: 'ok',
      remediation: null,
      host: 'auto',
      repo_root: '/test',
      payload_preview: null
    }
  ]

  const testDir = createTempEventsFile(events)
  const host = mockHost({
    workspace: { folder: testDir },
    storage: {}
  })

  const worker = await mountWorker(main, { host })
  const result = await worker.request('harness.events.get', { limit: 10 })

  assert.equal(result.events.length, 2)
  assert.equal(result.events[0].rule_id, 'HG-PRE-OK') // Most recent first
  assert.equal(result.events[1].rule_id, 'HG-BRONZE-READONLY')
  assert.deepEqual(worker.posts, [])
  assert.deepEqual(worker.refusals, [])
  await worker.deactivate()

  // Cleanup
  fs.rmSync(testDir, { recursive: true, force: true })
})

test('filters events by phase', async () => {
  const events: HookEvent[] = [
    { timestamp_utc: new Date().toISOString(), phase: 'pre', tool_name: 't1', target_path: null, decision: 'allow', rule_id: 'R1', reason: '', remediation: null, host: 'auto', repo_root: '/test', payload_preview: null },
    { timestamp_utc: new Date().toISOString(), phase: 'post', tool_name: 't2', target_path: null, decision: 'allow', rule_id: 'R2', reason: '', remediation: null, host: 'auto', repo_root: '/test', payload_preview: null },
    { timestamp_utc: new Date().toISOString(), phase: 'stop', tool_name: null, target_path: null, decision: 'deny', rule_id: 'R3', reason: '', remediation: null, host: 'auto', repo_root: '/test', payload_preview: null }
  ]

  const testDir = createTempEventsFile(events)
  const host = mockHost({ workspace: { folder: testDir }, storage: {} })
  const worker = await mountWorker(main, { host })

  const preOnly = await worker.request('harness.events.get', { phase: 'pre' })
  assert.equal(preOnly.events.length, 1)
  assert.equal(preOnly.events[0].phase, 'pre')

  const stopOnly = await worker.request('harness.events.get', { phase: 'stop' })
  assert.equal(stopOnly.events.length, 1)
  assert.equal(stopOnly.events[0].phase, 'stop')

  await worker.deactivate()
  fs.rmSync(testDir, { recursive: true, force: true })
})

test('subscribe/unsubscribe lifecycle', async () => {
  const testDir = createTempEventsFile([])
  const host = mockHost({ workspace: { folder: testDir }, storage: {} })
  const worker = await mountWorker(main, { host })

  // Subscribe
  const sub1 = await worker.request('harness.events.subscribe')
  assert.deepEqual(sub1, { subscribed: true })

  // Subscribe again (increment count)
  const sub2 = await worker.request('harness.events.subscribe')
  assert.deepEqual(sub2, { subscribed: true })

  // Unsubscribe once
  const unsub1 = await worker.request('harness.events.unsubscribe')
  assert.deepEqual(unsub1, { unsubscribed: true })

  // Unsubscribe again (should stop watching)
  const unsub2 = await worker.request('harness.events.unsubscribe')
  assert.deepEqual(unsub2, { unsubscribed: true })

  await worker.deactivate()
  fs.rmSync(testDir, { recursive: true, force: true })
})

test('handles missing events file gracefully', async () => {
  const testDir = fs.mkdtempSync(path.join(os.tmpdir(), 'harness-observer-test-'))
  const host = mockHost({ workspace: { folder: testDir }, storage: {} })
  const worker = await mountWorker(main, { host })

  const result = await worker.request('harness.events.get', { limit: 10 })
  assert.deepEqual(result.events, [])

  await worker.deactivate()
  fs.rmSync(testDir, { recursive: true, force: true })
})