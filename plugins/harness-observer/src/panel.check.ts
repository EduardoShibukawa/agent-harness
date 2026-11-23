// `orca plugin check` renders the panel once per scenario, each with the worker on a fresh
// host. Seed what the worker reads so check shows more than the first state.
import { defineCheck } from 'orca/testing'
import { HookEvent } from './protocol'

const sampleEvents: HookEvent[] = [
  {
    timestamp_utc: new Date(Date.now() - 10000).toISOString(),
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
  },
  {
    timestamp_utc: new Date(Date.now() - 5000).toISOString(),
    phase: 'pre',
    tool_name: 'read_file',
    target_path: 'src/main.rs',
    decision: 'allow',
    rule_id: 'HG-PRE-OK',
    reason: 'command satisfies PreToolUse invariants',
    remediation: null,
    host: 'antigravity',
    repo_root: '/test/repo',
    payload_preview: '{"toolCall":{"name":"read_file","args":{"Path":"src/main.rs"}}}'
  },
  {
    timestamp_utc: new Date().toISOString(),
    phase: 'post',
    tool_name: 'read_file',
    target_path: 'src/main.rs',
    decision: 'allow',
    rule_id: 'HG-POST-RESET',
    reason: 'clean execution reset circuit breaker',
    remediation: null,
    host: 'standard',
    repo_root: '/test/repo',
    payload_preview: null
  }
]

export default defineCheck({
  fresh: { storage: {} },
  withEvents: {
    storage: {
      'harness.watch.state': {
        filePath: '/test/repo/.storage/harness/hook_events.jsonl',
        position: 0,
        intervalId: null,
        subscribers: 0
      }
    }
  }
})