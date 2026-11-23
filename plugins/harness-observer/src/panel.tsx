// No build step: Orca strips the types and compiles the JSX when the panel loads.
import {
  atom,
  Badge,
  Box,
  Button,
  Heading,
  plugin,
  read,
  Row,
  set,
  Stack,
  Text,
  Toggle,
  type PanelContext
} from 'orca'
import { HookEvent } from './protocol'

/** All events, most recent first. */
const events = atom<HookEvent[]>([])
/** Loading state. */
const loading = atom<boolean>(true)
/** Subscription active. */
const subscribed = atom<boolean>(false)
/** Filter by phase. */
const phaseFilter = atom<'all' | 'pre' | 'post' | 'stop'>('all')
/** Filter by decision. */
const decisionFilter = atom<'all' | 'allow' | 'deny'>('all')
/** Search text. */
const searchText = atom<string>('')
/** Auto-scroll to new events. */
const autoScroll = atom<boolean>(true)

/** Runs once before the first render. */
export function setup(ctx: PanelContext): void {
  // Load initial events
  void loadEvents()

  // Subscribe to real-time events
  void subscribe()

  // Listen for real-time events
  ctx.subscriptions.push(
    plugin.on('harness.event', (payload: { event: HookEvent }) => {
      set(events, prev => [payload.event, ...prev])
    })
  )

  // Listen for subscription status
  ctx.subscriptions.push(
    plugin.on('harness.subscription', (payload: { active: boolean }) => {
      set(subscribed, payload.active)
    })
  )

  // Cleanup on unmount
  ctx.subscriptions.push({
    dispose: () => {
      void plugin.request('harness.events.unsubscribe')
    }
  })
}

async function loadEvents(): Promise<void> {
  set(loading, true)
  try {
    const answer = await plugin.request('harness.events.get', { limit: 200 })
    set(events, answer.events)
  } catch (err) {
    console.error('Failed to load events:', err)
  } finally {
    set(loading, false)
  }
}

async function subscribe(): Promise<void> {
  try {
    await plugin.request('harness.events.subscribe')
  } catch (err) {
    console.error('Failed to subscribe:', err)
  }
}

function formatTimestamp(ts: string): string {
  try {
    const date = new Date(ts)
    return date.toLocaleTimeString(undefined, {
      hour: '2-digit',
      minute: '2-digit',
      second: '2-digit',
      fractionalSecondDigits: 3
    })
  } catch {
    return ts
  }
}

function getDecisionColor(decision: 'allow' | 'deny'): 'success' | 'danger' | 'accent' | 'muted' {
  return decision === 'allow' ? 'success' : 'danger'
}

function getPhaseIcon(phase: string): string {
  switch (phase) {
    case 'pre': return '⚡'
    case 'post': return '✓'
    case 'stop': return '■'
    default: return '•'
  }
}

function filterEvents(evts: HookEvent[]): HookEvent[] {
  return evts.filter(e => {
    if (phaseFilter.current !== 'all' && e.phase !== phaseFilter.current) return false
    if (decisionFilter.current !== 'all' && e.decision !== decisionFilter.current) return false
    if (searchText.current) {
      const search = searchText.current.toLowerCase()
      const haystack = [
        e.tool_name,
        e.target_path,
        e.rule_id,
        e.reason,
        e.remediation,
        e.host,
        e.payload_preview
      ].filter(Boolean).join(' ').toLowerCase()
      if (!haystack.includes(search)) return false
    }
    return true
  })
}

function EventItem({ event }: { event: HookEvent }) {
  const color = getDecisionColor(event.decision)
  const phaseIcon = getPhaseIcon(event.phase)

  return (
    <Box
      padding="sm"
      borderBottom="1px solid var(--color-border-subtle)"
      background={event.decision === 'deny' ? 'var(--color-danger-subtle)' : 'transparent'}
    >
      <Row gap="sm" align="start">
        <Text weight="medium" size="xs" color="muted" width="60">
          {formatTimestamp(event.timestamp_utc)}
        </Text>
        <Badge tone={color} size="xs" style={{ minWidth: '50px' }}>
          {event.decision.toUpperCase()}
        </Badge>
        <Text size="xs" color="muted" width="30">
          {phaseIcon} {event.phase}
        </Text>
        <Text size="xs" weight="medium" width="120" truncate>
          {event.tool_name || '—'}
        </Text>
      </Row>
      {event.target_path && (
        <Row gap="sm" marginTop="xs" marginLeft="84px">
          <Text size="xs" color="muted" width="30">📄</Text>
          <Text size="xs" fontFamily="monospace" truncate>
            {event.target_path}
          </Text>
        </Row>
      )}
      <Row gap="sm" marginTop="xs" marginLeft="84px">
        <Text size="xs" color="muted" width="30">🏷</Text>
        <Text size="xs" weight="medium" color="accent" truncate>
          {event.rule_id}
        </Text>
      </Row>
      <Row gap="sm" marginTop="xs" marginLeft="84px">
        <Text size="xs" color="muted" width="30">💬</Text>
        <Text size="xs" truncate>
          {event.reason}
        </Text>
      </Row>
      {event.remediation && (
        <Row gap="sm" marginTop="xs" marginLeft="84px">
          <Text size="xs" color="muted" width="30">💡</Text>
          <Text size="xs" color="muted" truncate>
            {event.remediation}
          </Text>
        </Row>
      )}
      {event.payload_preview && (
        <Row gap="sm" marginTop="xs" marginLeft="84px">
          <Text size="xs" color="muted" width="30">📦</Text>
          <Text size="xs" fontFamily="monospace" color="muted" truncate>
            {event.payload_preview}
          </Text>
        </Row>
      )}
    </Box>
  )
}

export default function Panel() {
  const evts = read(events)
  const isLoading = read(loading)
  const isSubscribed = read(subscribed)
  const filtered = filterEvents(evts)
  const currentPhaseFilter = read(phaseFilter)
  const currentDecisionFilter = read(decisionFilter)

  return (
    <Stack gap="md" padding="md" flex={1}>
      {/* Header */}
      <Row justify="between" align="center">
        <Heading>Harness Observer</Heading>
        <Row gap="xs" align="center">
          <Badge tone={isSubscribed ? 'success' : 'muted'} size="xs">
            {isSubscribed ? 'Live' : 'Paused'}
          </Badge>
        </Row>
      </Row>

      {/* Filters */}
      <Stack gap="xs">
        <Row gap="sm" wrap>
          <Text size="sm" weight="medium">Phase:</Text>
          {(['all', 'pre', 'post', 'stop'] as const).map(p => (
            <Button
              key={p}
              variant={currentPhaseFilter === p ? 'solid' : 'ghost'}
              size="xs"
              onPress={() => set(phaseFilter, currentPhaseFilter === p ? 'all' : p)}
            >
              {p}
            </Button>
          ))}
        </Row>

        <Row gap="sm" wrap>
          <Text size="sm" weight="medium">Decision:</Text>
          {(['all', 'allow', 'deny'] as const).map(d => (
            <Button
              key={d}
              variant={currentDecisionFilter === d ? 'solid' : 'ghost'}
              size="xs"
              onPress={() => set(decisionFilter, currentDecisionFilter === d ? 'all' : d)}
            >
              {d}
            </Button>
          ))}
        </Row>

        <Row gap="sm" wrap align="center">
          <Button variant="ghost" size="xs" onPress={loadEvents}>
            Refresh
          </Button>
          <Button variant="ghost" size="xs" onPress={() => set(searchText, '')}>
            Clear Search
          </Button>
        </Row>
      </Stack>

      {/* Events List */}
      <Box flex={1} minHeight={200} border="1px solid var(--color-border)" borderRadius="md" overflow="hidden">
        {isLoading ? (
          <Box padding="lg" align="center">
            <Text muted>Loading events...</Text>
          </Box>
        ) : filtered.length === 0 ? (
          <Box padding="lg" align="center">
            <Text muted>No events match the current filters</Text>
          </Box>
        ) : (
          <Box flex={1} overflow="auto" maxHeight={400}>
            <Stack gap={0}>
              {filtered.map((event, idx) => (
                <EventItem key={`${event.timestamp_utc}-${idx}`} event={event} />
              ))}
            </Stack>
          </Box>
        )}
      </Box>

      {/* Stats */}
      <Row gap="md" justify="end">
        <Text size="xs" color="muted">
          Total: {evts.length} | Showing: {filtered.length}
        </Text>
      </Row>
    </Stack>
  )
}