// The panel <-> worker contract, declared once: src/panel.tsx and src/worker.ts both read it.
export {}

declare module 'orca' {
  interface PluginRequests {
    /** Get all hook events from the log file. */
    'harness.events.get': {
      input: { limit?: number; phase?: 'pre' | 'post' | 'stop' };
      output: { events: HookEvent[] };
    }
    /** Subscribe to real-time hook events. */
    'harness.events.subscribe': { output: { subscribed: boolean } }
    /** Unsubscribe from real-time hook events. */
    'harness.events.unsubscribe': { output: { unsubscribed: boolean } }
  }
  interface PluginPanelEvents {
    /** Posted to every open panel when a new hook event arrives. */
    'harness.event': { event: HookEvent }
    /** Posted when the subscription starts/stops. */
    'harness.subscription': { active: boolean }
  }
}

/** Hook event as logged by hkit. */
export interface HookEvent {
  timestamp_utc: string
  phase: 'pre' | 'post' | 'stop'
  tool_name: string | null
  target_path: string | null
  decision: 'allow' | 'deny'
  rule_id: string
  reason: string
  remediation: string | null
  host: string
  repo_root: string
  payload_preview: string | null
}