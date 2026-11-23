// `orca plugin test .` runs this in Node with the same runtime and checks Orca uses.
import { assert, mockHost, mount, test } from 'orca/testing'
import * as panel from './panel'
import { HookEvent } from './protocol'

const sampleEvent: HookEvent = {
  timestamp_utc: new Date().toISOString(),
  phase: 'pre',
  tool_name: 'write_file',
  target_path: 'data/bronze.csv',
  decision: 'deny',
  rule_id: 'HG-BRONZE-READONLY',
  reason: 'blocked mutating tool on protected Bronze path',
  remediation: 'Use a detached worktree outside Bronze.',
  host: 'standard',
  repo_root: '/test/repo',
  payload_preview: '{"toolCall":{"name":"write_file","args":{"Path":"data/bronze.csv"}}}'
}

test('loads events and displays them', async () => {
  const host = mockHost({
    requests: {
      'harness.events.get': () => ({ events: [sampleEvent] }),
      'harness.events.subscribe': () => ({ subscribed: true })
    }
  })
  const view = await mount(panel, { host })

  // Wait for events to load
  await view.waitFor(() => view.find({ text: 'HG-BRONZE-READONLY' }))

  assert.ok(view.find({ text: 'HG-BRONZE-READONLY' }))
  assert.ok(view.find({ text: 'data/bronze.csv' }))
  assert.ok(view.find({ text: 'DENY' }))
  assert.deepEqual(view.errors, [])
  assert.deepEqual(view.refusals, [])
  await view.unmount()
})

test('receives real-time events via harness.event', async () => {
  const host = mockHost({
    requests: {
      'harness.events.get': () => ({ events: [] }),
      'harness.events.subscribe': () => ({ subscribed: true })
    }
  })
  const view = await mount(panel, { host })

  // Wait for initial load
  await view.waitFor(() => view.find({ text: 'Total: 0' }))

  // Post a new event
  await view.post('harness.event', { event: sampleEvent })

  assert.ok(view.find({ text: 'HG-BRONZE-READONLY' }))
  assert.ok(view.find({ text: 'Total: 1' }))
  assert.deepEqual(view.errors, [])
  assert.deepEqual(view.refusals, [])
  await view.unmount()
})

test('filters events by phase and decision', async () => {
  const allowEvent: HookEvent = {
    ...sampleEvent,
    timestamp_utc: new Date(Date.now() + 1000).toISOString(),
    decision: 'allow',
    rule_id: 'HG-PRE-OK',
    reason: 'command satisfies PreToolUse invariants',
    remediation: null
  }

  const host = mockHost({
    requests: {
      'harness.events.get': () => ({ events: [sampleEvent, allowEvent] }),
      'harness.events.subscribe': () => ({ subscribed: true })
    }
  })
  const view = await mount(panel, { host })

  await view.waitFor(() => view.find({ text: 'Total: 2' }))

  // Filter by deny
  await view.press({ text: 'Filter Decision' })
  await view.press({ text: 'deny' })

  await view.waitFor(() => view.find({ text: 'Showing: 1' }))
  assert.ok(view.find({ text: 'HG-BRONZE-READONLY' }))
  assert.ok(!view.find({ text: 'HG-PRE-OK' }))

  // Clear filter
  await view.press({ text: 'Filter Decision' })
  await view.waitFor(() => view.find({ text: 'Showing: 2' }))

  assert.deepEqual(view.errors, [])
  assert.deepEqual(view.refusals, [])
  await view.unmount()
})