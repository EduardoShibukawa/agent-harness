// Pure synchronous policy checks shared between the Orca worker plugin and lifecycle hooks.
import { existsSync, readFileSync } from 'node:fs'
import { dirname, isAbsolute, resolve } from 'node:path'

export type PolicyDecision = { allow: true } | { allow: false; reason: string }

const ALTI_MARKER = 'harness/governance/GOV-004-agent-harness.md'

export function isAltiRepo(dir: string): boolean {
  return Boolean(dir) && existsSync(resolve(dir, ALTI_MARKER))
}

export function findAltiRepoRoot(targetPath: string): string | null {
  if (!targetPath || !isAbsolute(targetPath)) return null
  let cur = resolve(targetPath)
  while (true) {
    if (isAltiRepo(cur)) return cur
    const parent = dirname(cur)
    if (parent === cur) return null
    cur = parent
  }
}

// Shell separators (`;`, `&`, `|`) bound a pattern: flags after them belong to the *next*
// command, so `git status && sed -n 1,5p x` must not look like `git ... -n` (GOV-004).
// SQL/DB and data/ patterns below intentionally match the raw command line.
const BYPASS_PATTERNS: readonly { pattern: RegExp; reason: string }[] = [
  { pattern: /\bDROP\s+TRIGGER\b/i, reason: 'blocked: dropping SQLite append-only ledger triggers violates ADR-002' },
  { pattern: /\bDISABLE\s+TRIGGER\b/i, reason: 'blocked: disabling SQLite append-only ledger triggers violates ADR-002' },
  { pattern: /\bPRAGMA\s+ignore_check_constraints\b/i, reason: 'blocked: bypassing SQLite constraints violates ADR-002' },
  { pattern: /\brm\b[^\n]*\.git\/hooks\//, reason: 'blocked: deleting .git/hooks removes the GOV-004 harness gates' },
  {
    pattern: /\bALTER\s+TABLE\b.*\bDROP\b/i,
    reason: 'blocked: dropping columns/constraints violates ADR-002 append-only ledgers',
  },
]

// Git gate bypasses are evaluated per *unquoted* shell segment (see splitShellSegments), so a
// flag belonging to a later command (`sed -n`, `grep -n`) or a quoted separator inside a commit
// message never hides — or invents — a `git` bypass (GOV-004).
const GIT_BYPASS_PATTERNS: readonly { pattern: RegExp; reason: string }[] = [
  { pattern: /\bgit\b.*--no-verify\b/, reason: 'blocked: --no-verify bypasses GOV-004 harness gates' },
  {
    pattern: /\bgit\b.*-c\s+core\.hooksPath\b/,
    reason: 'blocked: -c core.hooksPath redirects git past the GOV-004 harness gates',
  },
]

// Commands that mutate paths inside data/ (ATR-D01: raw exports are read-only).
const DATA_MUTATION_PATTERNS: readonly RegExp[] = [
  /(?:>|>>|\btee\s+(?:-a\s+)?)\s*["']?(?:\.\/)?data\//,
  /\b(?:rm|rmdir|unlink|mv|cp|truncate|touch|mkdir|chmod|chown|sed\s+-i|perl\s+-[pi])\b[^\n]*\bdata\//,
  /\bgit\s+(?:rm|mv)\b[^\n]*\bdata\//,
  /\bdd\b[^\n]*\bof=["']?(?:\.\/)?data\//,
  /\bpython(?:3(?:\.\d+)?)?\b[^\n]*\bdata\/[^\n]*['"][wa]\+?['"]/,
  /\bgit\s+checkout\b[^\n]*\bdata\//,
]

export function isDataPath(filePath: string): boolean {
  const normalized = filePath.replaceAll('\\', '/').replace(/^\.\//, '')
  return normalized === 'data' || normalized.startsWith('data/') || normalized.includes('/data/')
}

/**
 * Blanks the characters inside single- and double-quoted spans (keeping the quote characters and
 * the string length) so a quoted shell separator never splits a command:
 * `git commit -m "fix lint & types" --no-verify` is ONE segment, not two. Backslash escapes are
 * honoured inside double quotes, matching shell semantics (GOV-004).
 */
export function maskQuotedContent(text: string): string {
  let masked = ''
  let quote: '"' | "'" | null = null
  for (let i = 0; i < text.length; i += 1) {
    const ch = text[i]
    if (quote === '"') {
      if (ch === '\\' && i + 1 < text.length) {
        masked += '  '
        i += 1
        continue
      }
      if (ch === '"') {
        quote = null
        masked += ch
        continue
      }
      masked += ' '
      continue
    }
    if (quote === "'") {
      if (ch === "'") {
        quote = null
        masked += ch
        continue
      }
      masked += ' '
      continue
    }
    if (ch === '"' || ch === "'") {
      quote = ch
      masked += ch
      continue
    }
    masked += ch
  }
  return masked
}

// Git options that take their value as the next token (`git -C dir commit`), so the value is never
// mistaken for the subcommand.
const GIT_GLOBAL_OPTIONS_WITH_VALUE = new Set(['-C', '-c', '--git-dir', '--work-tree', '--namespace', '--super-prefix'])
// `git commit` short options whose value is the rest of the cluster (`-mfix`, `-Fmsg.txt`), so an
// `n` after one of them is part of the value, not `--no-verify`.
const COMMIT_SHORT_OPTIONS_WITH_VALUE = /[mFCctSu]/

/** Returns the git subcommand and its arguments in one (already masked) shell segment, or null. */
export function gitSubcommand(segment: string): { name: string; args: string[] } | null {
  const tokens = segment.split(/\s+/).filter(Boolean)
  const gitIndex = tokens.findIndex((token) => token === 'git' || token.endsWith('/git'))
  if (gitIndex < 0) return null
  let i = gitIndex + 1
  while (i < tokens.length && tokens[i].startsWith('-')) {
    i += GIT_GLOBAL_OPTIONS_WITH_VALUE.has(tokens[i]) ? 2 : 1
  }
  if (i >= tokens.length) return null
  return { name: tokens[i], args: tokens.slice(i + 1) }
}

/**
 * `-n` means `--no-verify` only for `git commit`; elsewhere it is harmless (`git log -n 3` is
 * `--max-count`, `git push -n` a dry run, `git merge/rebase -n` is `--no-stat`, `git
 * cherry-pick/revert -n` is `--no-commit`). It still counts inside a short-option cluster
 * (`git commit -an`), unless a value-taking option earlier in the cluster swallowed it (`-mnote`).
 */
export function isGitCommitShortNoVerify(segment: string): boolean {
  const command = gitSubcommand(segment)
  if (!command || command.name !== 'commit') return false
  for (const arg of command.args) {
    if (arg === '--') return false
    if (!/^-[A-Za-z]+$/.test(arg)) continue
    for (const flag of arg.slice(1)) {
      if (flag === 'n') return true
      if (COMMIT_SHORT_OPTIONS_WITH_VALUE.test(flag)) break
    }
  }
  return false
}

const SHELL_SEPARATORS = /&&|\|\||[;|\n]/

/** Splits a command line on the shell separators (`&&`, `||`, `;`, `|`, newline) that are unquoted. */
export function splitShellSegments(text: string): string[] {
  return maskQuotedContent(text)
    .split(SHELL_SEPARATORS)
    .map((segment) => segment.trim())
    .filter((segment) => segment.length > 0)
}

export function checkCommandText(text: string): PolicyDecision {
  for (const rule of BYPASS_PATTERNS) {
    if (rule.pattern.test(text)) {
      return { allow: false, reason: rule.reason }
    }
  }
  for (const segment of splitShellSegments(text)) {
    for (const rule of GIT_BYPASS_PATTERNS) {
      if (rule.pattern.test(segment)) {
        return { allow: false, reason: rule.reason }
      }
    }
    if (isGitCommitShortNoVerify(segment)) {
      return { allow: false, reason: 'blocked: git commit -n (--no-verify) bypasses GOV-004 harness gates' }
    }
  }
  for (const rx of DATA_MUTATION_PATTERNS) {
    if (rx.test(text)) {
      return { allow: false, reason: 'blocked: data/ is read-only (ATR-D01)' }
    }
  }
  return { allow: true }
}

type LedgerEntry = {
  id: string
  module: string
  root_cause_class: string
  fix_type: string
}

const PATCH_TYPES = new Set(['point_fix', 'regex_patch'])
const RESOLUTION_TYPES = new Set(['arch_refactor', 'lint_rule', 'property_test'])

/**
 * Returns unresolved N >= 3 hotspots from harness/governance/feedback_ledger.jsonl.
 * Synchronous and allocation-light so Orca hooks stay well below the <200ms budget.
 */
export function unresolvedHotspots(repoRoot: string): Map<string, string[]> {
  const ledgerPath = resolve(repoRoot, 'harness/governance/feedback_ledger.jsonl')
  const streaks = new Map<string, string[]>()
  if (!existsSync(ledgerPath)) return new Map()

  const raw = readFileSync(ledgerPath, 'utf8')
  for (const line of raw.split('\n')) {
    const trimmed = line.trim()
    if (!trimmed) continue
    let entry: LedgerEntry
    try {
      entry = JSON.parse(trimmed) as LedgerEntry
    } catch {
      continue
    }
    if (!entry.module || !entry.root_cause_class || !entry.fix_type) continue
    const key = `${entry.module}::${entry.root_cause_class}`
    if (PATCH_TYPES.has(entry.fix_type)) {
      const list = streaks.get(key) ?? []
      list.push(entry.id)
      streaks.set(key, list)
    } else if (RESOLUTION_TYPES.has(entry.fix_type)) {
      streaks.set(key, [])
    }
  }

  const out = new Map<string, string[]>()
  for (const [key, ids] of streaks.entries()) {
    if (ids.length >= 3) {
      const [mod] = key.split('::')
      const existing = out.get(mod) ?? []
      out.set(mod, [...existing, ...ids])
    }
  }
  return out
}

export function checkFileMutation(filePath: string, repoRoot?: string): PolicyDecision {
  if (isDataPath(filePath)) {
    return { allow: false, reason: `blocked: ${filePath} is inside read-only data/ (ATR-D01)` }
  }
  if (repoRoot) {
    const normalized = filePath.replaceAll('\\', '/').replace(/^\.\//, '')
    const hotspots = unresolvedHotspots(repoRoot)
    for (const [mod, ids] of hotspots.entries()) {
      if (normalized === mod || normalized.endsWith(`/${mod}`)) {
        return {
          allow: false,
          reason: `blocked: ${mod} has >=3 unresolved point-fixes (${ids.join(', ')}) — refactor the abstraction instead (GOV-004)`,
        }
      }
    }
  }
  return { allow: true }
}

export function extractTargetPath(input: unknown): string | null {
  if (!input || typeof input !== 'object') return null
  const obj = input as Record<string, unknown>
  for (const key of ['path', 'file_path', 'filePath', 'Path', 'target_file', 'TargetFile']) {
    if (typeof obj[key] === 'string' && obj[key]) return obj[key] as string
  }
  return null
}

export function extractShellCommand(input: unknown): string | null {
  if (!input || typeof input !== 'object') return null
  const obj = input as Record<string, unknown>
  for (const key of ['command', 'cmd', 'CommandLine', 'script']) {
    if (typeof obj[key] === 'string' && obj[key]) return obj[key] as string
  }
  return null
}

const WRITE_TOOLS = new Set([
  'write',
  'edit',
  'write_file',
  'edit_file',
  'replace_file_content',
  'multi_replace_file_content',
  'write_to_file',
  'delete',
])

const SHELL_TOOLS = new Set(['bash', 'shell', 'run_command', 'terminal', 'exec'])

export function checkPromptText(prompt: string): PolicyDecision {
  if (/(?:^|\s)--no-verify(?=\s|$)/.test(prompt)) {
    return { allow: false, reason: 'blocked: prompts must not instruct --no-verify (GOV-004)' }
  }
  return { allow: true }
}

export function checkAgentTool(
  toolName: string,
  input: unknown,
  repoRoot?: string,
): PolicyDecision {
  const lower = toolName.toLowerCase()
  if (SHELL_TOOLS.has(lower)) {
    const cmd = extractShellCommand(input)
    if (cmd) return checkCommandText(cmd)
  }
  if (WRITE_TOOLS.has(lower) || lower.includes('write') || lower.includes('edit')) {
    const target = extractTargetPath(input)
    if (target) return checkFileMutation(target, repoRoot)
  }
  return { allow: true }
}
