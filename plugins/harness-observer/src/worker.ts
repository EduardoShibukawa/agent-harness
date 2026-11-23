// The plugin's worker. Watches .storage/harness/hook_events.jsonl and pushes events to panels.
import type { OrcaWorkerApi } from 'orca/worker'
import { HookEvent } from './protocol'
import * as fs from 'fs'
import * as path from 'path'

interface WatchState {
  filePath: string
  position: number
  intervalId: NodeJS.Timeout | null
  subscribers: number
}

const WATCH_STATE_KEY = 'harness.watch.state'

function getHarnessRoot(orca: OrcaWorkerApi): string {
  // The worker runs in the context of the workspace. Try to find the harness root.
  // We'll use the workspace folder or fall back to cwd.
  return ((orca.workspace as any)?.folder as string | undefined) || process.cwd()
}

function getEventsPath(orca: OrcaWorkerApi): string {
  const root = getHarnessRoot(orca)
  return path.join(root, '.storage', 'harness', 'hook_events.jsonl')
}

function parseEvent(line: string): HookEvent | null {
  try {
    return JSON.parse(line.trim()) as HookEvent
  } catch {
    return null
  }
}

async function readNewEvents(filePath: string, fromPosition: number): Promise<{ events: HookEvent[]; newPosition: number }> {
  const events: HookEvent[] = []
  let newPosition = fromPosition

  try {
    const stats = fs.statSync(filePath)
    if (stats.size < fromPosition) {
      // File was truncated/rotated
      newPosition = 0
    }

    if (stats.size > fromPosition) {
      const buffer = Buffer.alloc(stats.size - fromPosition)
      const fd = fs.openSync(filePath, 'r')
      fs.readSync(fd, buffer, 0, buffer.length, fromPosition)
      fs.closeSync(fd)

      const content = buffer.toString('utf8')
      const lines = content.split('\n')
      for (const line of lines) {
        if (line.trim()) {
          const event = parseEvent(line)
          if (event) events.push(event)
        }
      }
      newPosition = stats.size
    }
  } catch (err) {
    // File doesn't exist yet or other error - ignore
  }

  return { events, newPosition }
}

export default function activate(orca: OrcaWorkerApi): void {
  // Request: get historical events
  orca.panels.handle('harness.events.get', async ({ limit = 100, phase }) => {
    const filePath = getEventsPath(orca)
    const events: HookEvent[] = []

    try {
      if (fs.existsSync(filePath)) {
        const content = fs.readFileSync(filePath, 'utf8')
        const lines = content.trim().split('\n').filter(l => l.trim())
        for (const line of lines) {
          const event = parseEvent(line)
          if (event && (!phase || event.phase === phase)) {
            events.push(event)
          }
        }
      }
    } catch {
      // Ignore errors
    }

    // Return most recent first, limited
    const sorted = events.sort((a, b) => b.timestamp_utc.localeCompare(a.timestamp_utc))
    return { events: sorted.slice(0, limit) }
  })

  // Request: subscribe to real-time events
  orca.panels.handle('harness.events.subscribe', async () => {
    const state = (await orca.storage.get(WATCH_STATE_KEY)) as WatchState | undefined

    if (!state) {
      // First subscriber - start watching
      const filePath = getEventsPath(orca)
      const initialStats = fs.existsSync(filePath) ? fs.statSync(filePath) : null
      const newState: WatchState = {
        filePath,
        position: initialStats?.size || 0,
        intervalId: null,
        subscribers: 1
      }

      // Start polling interval
      newState.intervalId = setInterval(async () => {
        const currentState = (await orca.storage.get(WATCH_STATE_KEY)) as WatchState | undefined
        if (!currentState || !currentState.intervalId) return

        const { events, newPosition } = await readNewEvents(currentState.filePath, currentState.position)
        if (events.length > 0) {
          currentState.position = newPosition
          await orca.storage.set(WATCH_STATE_KEY, currentState)

          // Push to all open panels
          for (const event of events) {
            orca.panels.post('harness.event', { event })
          }
        }
      }, 500) // Poll every 500ms

      await orca.storage.set(WATCH_STATE_KEY, newState)
      orca.panels.post('harness.subscription', { active: true })
    } else {
      // Increment subscriber count
      state.subscribers += 1
      await orca.storage.set(WATCH_STATE_KEY, state)
    }

    return { subscribed: true }
  })

  // Request: unsubscribe
  orca.panels.handle('harness.events.unsubscribe', async () => {
    const state = (await orca.storage.get(WATCH_STATE_KEY)) as WatchState | undefined

    if (state) {
      state.subscribers = Math.max(0, state.subscribers - 1)
      if (state.subscribers === 0 && state.intervalId) {
        clearInterval(state.intervalId)
        state.intervalId = null
        orca.panels.post('harness.subscription', { active: false })
      }
      await orca.storage.set(WATCH_STATE_KEY, state)
    }

    return { unsubscribed: true }
  })
}