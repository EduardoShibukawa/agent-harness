import { mkdtempSync, mkdirSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { assert, mockHost, mountWorker, test } from 'orca/testing'
import * as main from './worker'

const send = (text: string) => ({ terminalId: 't1', text, enter: true, inputKind: 'driving' as const })

test('denies writes/deletes to data/ and --no-verify / trigger bypasses on terminal.send', async () => {
  const worker = await mountWorker(main)

  const rmData = await worker.hooks.fire('terminal.send', send('rm -rf data/crm/customers.csv'))
  assert.equal(rmData.kind, 'deny')

  const noVerify = await worker.hooks.fire('terminal.send', send('git commit --no-verify -m "skip"'))
  assert.equal(noVerify.kind, 'deny')

  const dropTrigger = await worker.hooks.fire('terminal.send', send('sqlite3 .storage/oltp/state.db "DROP TRIGGER t1"'))
  assert.equal(dropTrigger.kind, 'deny')

  const safe = await worker.hooks.fire('terminal.send', send('python harness/scripts/verify.py --fast'))
  assert.equal(safe.kind, 'continue')

  await worker.deactivate()
})

test('denies indirect data/ mutations and git hook bypasses on terminal.send', async () => {
  const worker = await mountWorker(main)

  const hooksPath = await worker.hooks.fire(
    'terminal.send',
    send('git -c core.hooksPath=/dev/null commit -m "skip the gate"'),
  )
  assert.equal(hooksPath.kind, 'deny')

  const removeHooks = await worker.hooks.fire('terminal.send', send('rm -rf .git/hooks/pre-commit'))
  assert.equal(removeHooks.kind, 'deny')

  const alterDrop = await worker.hooks.fire(
    'terminal.send',
    send('sqlite3 .storage/oltp/state.db "ALTER TABLE budget_ledger DROP COLUMN spent_cents"'),
  )
  assert.equal(alterDrop.kind, 'deny')

  const ddOf = await worker.hooks.fire('terminal.send', send('dd if=/dev/zero of=data/crm/customers.csv bs=1 count=1'))
  assert.equal(ddOf.kind, 'deny')

  const pythonWrite = await worker.hooks.fire(
    'terminal.send',
    send("python -c \"open('data/billing/invoices.csv', 'w').write('x')\""),
  )
  assert.equal(pythonWrite.kind, 'deny')

  const checkout = await worker.hooks.fire('terminal.send', send('git checkout -- data/crm/customers.csv'))
  assert.equal(checkout.kind, 'deny')

  const readOnly = await worker.hooks.fire('terminal.send', send('head -5 data/crm/customers.csv'))
  assert.equal(readOnly.kind, 'continue')

  await worker.deactivate()
})

test('denies data/ edits on editor.save.before and agent.tool.before', async () => {
  const worker = await mountWorker(main)

  const saveData = await worker.hooks.fire('editor.save.before', {
    workspaceId: 'w1',
    path: 'data/billing/invoices.csv',
    text: 'corrupted',
  })
  assert.equal(saveData.kind, 'deny')

  const saveSrc = await worker.hooks.fire('editor.save.before', {
    workspaceId: 'w1',
    path: 'src/copilot/turn_plan.py',
    text: '# ok',
  })
  assert.equal(saveSrc.kind, 'continue')

  const toolWriteData = await worker.hooks.fire('agent.tool.before', {
    agent: 'claude',
    workspaceId: 'w1',
    tool: 'write_file',
    input: { path: 'data/crm/customers.csv', content: 'x' },
  })
  assert.equal(toolWriteData.kind, 'deny')

  const toolSafe = await worker.hooks.fire('agent.tool.before', {
    agent: 'claude',
    workspaceId: 'w1',
    tool: 'read_file',
    input: { path: 'data/crm/customers.csv' },
  })
  assert.equal(toolSafe.kind, 'continue')

  await worker.deactivate()
})

test('blocks edits to unresolved N>=3 hotspot modules via rules.checkFileMutation', async () => {
  const { checkFileMutation } = await import('./rules')
  const tmp = mkdtempSync(join(tmpdir(), 'alti-hotspot-'))
  try {
    mkdirSync(join(tmp, 'harness', 'governance'), { recursive: true })
    const rows = [
      { id: 'P-1', module: 'src/example.py', root_cause_class: 'x', fix_type: 'point_fix' },
      { id: 'P-2', module: 'src/example.py', root_cause_class: 'x', fix_type: 'point_fix' },
      { id: 'P-3', module: 'src/example.py', root_cause_class: 'x', fix_type: 'regex_patch' },
    ]
    writeFileSync(
      join(tmp, 'harness', 'governance', 'feedback_ledger.jsonl'),
      rows.map((r) => JSON.stringify(r)).join('\n') + '\n',
      'utf8',
    )
    const blocked = checkFileMutation('src/example.py', tmp)
    assert.equal(blocked.allow, false)

    rows.push({ id: 'P-4', module: 'src/example.py', root_cause_class: 'x', fix_type: 'arch_refactor' })
    writeFileSync(
      join(tmp, 'harness', 'governance', 'feedback_ledger.jsonl'),
      rows.map((r) => JSON.stringify(r)).join('\n') + '\n',
      'utf8',
    )
    const allowed = checkFileMutation('src/example.py', tmp)
    assert.equal(allowed.allow, true)
  } finally {
    rmSync(tmp, { recursive: true, force: true })
  }
})

test('agent.prompt.before and workspace.create.after behave as configured', async () => {
  const worker = await mountWorker(main)

  const deniedPrompt = await worker.hooks.fire('agent.prompt.before', {
    agent: 'claude',
    terminalId: 't1',
    prompt: 'commit with --no-verify',
    inputKind: 'driving',
  })
  assert.equal(deniedPrompt.kind, 'deny')

  const okPrompt = await worker.hooks.fire('agent.prompt.before', {
    agent: 'claude',
    terminalId: 't1',
    prompt: 'run verify --fast',
    inputKind: 'driving',
  })
  assert.equal(okPrompt.kind, 'continue')

  await worker.deactivate()
})

test('scopes git bypass patterns at shell separators so later commands are not flagged', async () => {
  const worker = await mountWorker(main)

  // `-n` / `--no-verify` belong to the *next* command after &&, ||, ; or |.
  const chainedSed = await worker.hooks.fire(
    'terminal.send',
    send('git status && sed -n 1,5p harness/skills/review/SKILL.md'),
  )
  assert.equal(chainedSed.kind, 'continue')

  const pipedGrep = await worker.hooks.fire('terminal.send', send('git diff main..HEAD | grep -n foo'))
  assert.equal(pipedGrep.kind, 'continue')

  const semicolonSed = await worker.hooks.fire('terminal.send', send('git status; sed -n 1,5p README.md'))
  assert.equal(semicolonSed.kind, 'continue')

  // A real bypass stays blocked, with or without a leading command.
  const directGitN = await worker.hooks.fire('terminal.send', send('git commit -n -m x'))
  assert.equal(directGitN.kind, 'deny')

  const chainedGitN = await worker.hooks.fire('terminal.send', send('git status && git commit -n -m x'))
  assert.equal(chainedGitN.kind, 'deny')

  const chainedNoVerify = await worker.hooks.fire('terminal.send', send('git status && git commit --no-verify -m x'))
  assert.equal(chainedNoVerify.kind, 'deny')

  await worker.deactivate()
})

test('quoted separators never hide a git gate bypass', async () => {
  const worker = await mountWorker(main)

  // The separators live inside quotes, so each of these is ONE command: still a bypass.
  const noVerifyAmp = await worker.hooks.fire(
    'terminal.send',
    send('git commit -m "fix lint & types" --no-verify'),
  )
  assert.equal(noVerifyAmp.kind, 'deny')

  const shortNSemicolon = await worker.hooks.fire('terminal.send', send('git commit -m "a; b" -n'))
  assert.equal(shortNSemicolon.kind, 'deny')

  const noVerifyPipe = await worker.hooks.fire('terminal.send', send("git commit -m 'x|y' --no-verify"))
  assert.equal(noVerifyPipe.kind, 'deny')

  const pushAmp = await worker.hooks.fire('terminal.send', send('git push origin "feat&x" --no-verify'))
  assert.equal(pushAmp.kind, 'deny')

  const hooksPath = await worker.hooks.fire(
    'terminal.send',
    send('git -c core.hooksPath=/dev/null commit -m "a && b"'),
  )
  assert.equal(hooksPath.kind, 'deny')

  // Raw SQL text is still matched verbatim (quotes included).
  const dropTrigger = await worker.hooks.fire(
    'terminal.send',
    send("sqlite3 .storage/oltp/state.db 'DROP TRIGGER t1'"),
  )
  assert.equal(dropTrigger.kind, 'deny')

  // Quoting a *different* command's flags stays allowed.
  const quotedReads = await worker.hooks.fire('terminal.send', send('git log --oneline -1 && grep -n "x" README.md'))
  assert.equal(quotedReads.kind, 'continue')

  await worker.deactivate()
})

test('git -n is a bypass only for git commit, including short-option clusters', async () => {
  const worker = await mountWorker(main)

  // `-n` is --max-count / --dry-run / --no-stat / --no-commit outside `git commit`.
  for (const command of [
    'git log -n 3 --oneline origin/main',
    'git -C /tmp/repo log -n 1',
    'git push -n origin main',
    'git merge -n feature',
    'git rebase -n main',
    'git cherry-pick -n abc1234',
    'git revert -n HEAD',
    'git clean -n',
    'git log --grep commit -n 3',
    'git commit -mnote',
    'git commit -m x -- -n',
  ]) {
    const result = await worker.hooks.fire('terminal.send', send(command))
    assert.equal(result.kind, 'continue', command)
  }

  for (const command of [
    'git commit -n -m x',
    'git commit -an -m x',
    'git commit -nm x',
    'git -C /tmp/repo commit -n -m x',
    'git -c user.name=x commit -m "a & b" -n',
    '/usr/bin/git commit -n -m x',
    'git log -n 1 && git commit -n -m x',
  ]) {
    const result = await worker.hooks.fire('terminal.send', send(command))
    assert.equal(result.kind, 'deny', command)
  }

  await worker.deactivate()
})

test('does not misclassify a terminal whose workspace is absent from workspace.list', async () => {
  const altiTmp = mkdtempSync(join(tmpdir(), 'alti-fallback-'))
  try {
    mkdirSync(join(altiTmp, 'harness', 'governance'), { recursive: true })
    writeFileSync(join(altiTmp, 'harness', 'governance', 'GOV-004-agent-harness.md'), '# GOV-004\n', 'utf8')

    const host = mockHost({
      capabilities: ['workspace:read'],
      results: {
        'workspace.list': {
          workspaces: [{ id: 'ws-alti', kind: 'worktree', name: 'alti', path: altiTmp, branch: 'main', hostId: 'local' }],
          truncated: true,
        },
        'workspace.readContext': {
          workspaceId: 'ws-unlisted',
          branch: 'main',
          displayName: 'unrelated',
          terminals: [{ id: 't-unlisted' }],
        },
      },
    })

    const worker = await mountWorker(main, { host })
    const otherTerm = await worker.hooks.fire('terminal.send', {
      terminalId: 't-unlisted',
      text: 'rm data/temp.csv',
      enter: true,
      inputKind: 'driving',
    })
    assert.equal(otherTerm.kind, 'continue')

    await worker.deactivate()
  } finally {
    rmSync(altiTmp, { recursive: true, force: true })
  }
})

test('scopes enforcement to alti workspaces and skips unrelated repos', async () => {
  const altiTmp = mkdtempSync(join(tmpdir(), 'alti-ws-'))
  const otherTmp = mkdtempSync(join(tmpdir(), 'other-ws-'))
  try {
    mkdirSync(join(altiTmp, 'harness', 'governance'), { recursive: true })
    writeFileSync(join(altiTmp, 'harness', 'governance', 'GOV-004-agent-harness.md'), '# GOV-004\n', 'utf8')
    const hotspotRows = [
      { id: 'P-1', module: 'src/hot.py', root_cause_class: 'x', fix_type: 'point_fix' },
      { id: 'P-2', module: 'src/hot.py', root_cause_class: 'x', fix_type: 'point_fix' },
      { id: 'P-3', module: 'src/hot.py', root_cause_class: 'x', fix_type: 'regex_patch' },
    ]
    writeFileSync(
      join(altiTmp, 'harness', 'governance', 'feedback_ledger.jsonl'),
      hotspotRows.map((r) => JSON.stringify(r)).join('\n') + '\n',
      'utf8',
    )

    const host = mockHost({
      capabilities: ['workspace:read'],
      results: {
        'workspace.list': {
          workspaces: [
            { id: 'ws-alti', kind: 'worktree', name: 'alti', path: altiTmp, branch: 'main', hostId: 'local' },
            { id: 'ws-other', kind: 'worktree', name: 'other', path: otherTmp, branch: 'main', hostId: 'local' },
          ],
          truncated: false,
        },
        'workspace.readContext': {
          workspaceId: 'ws-other',
          branch: 'main',
          displayName: 'other',
          terminals: [{ id: 't-other' }],
        },
      },
    })

    const worker = await mountWorker(main, { host })

    // Unrelated repo: never blocked on data/ or --no-verify.
    const otherSave = await worker.hooks.fire('editor.save.before', {
      workspaceId: 'ws-other',
      path: 'data/seed.json',
      text: '{}',
    })
    assert.equal(otherSave.kind, 'continue')

    const otherTerm = await worker.hooks.fire('terminal.send', {
      terminalId: 't-other',
      text: 'rm data/temp.csv',
      enter: true,
      inputKind: 'driving',
    })
    assert.equal(otherTerm.kind, 'continue')

    const otherAbsPath = await worker.hooks.fire('agent.tool.before', {
      agent: 'claude',
      workspaceId: null,
      tool: 'write_file',
      input: { path: '/tmp/other-project/data/new.csv' },
    })
    assert.equal(otherAbsPath.kind, 'continue')

    // Alti workspace: blocks both data/ and unresolved N>=3 hotspot resolved from ws-alti's ledger.
    const altiHotspot = await worker.hooks.fire('agent.tool.before', {
      agent: 'claude',
      workspaceId: 'ws-alti',
      tool: 'edit_file',
      input: { path: 'src/hot.py' },
    })
    assert.equal(altiHotspot.kind, 'deny')

    const altiData = await worker.hooks.fire('editor.save.before', {
      workspaceId: 'ws-alti',
      path: 'data/customers.csv',
      text: 'bad',
    })
    assert.equal(altiData.kind, 'deny')

    await worker.deactivate()
  } finally {
    rmSync(altiTmp, { recursive: true, force: true })
    rmSync(otherTmp, { recursive: true, force: true })
  }
})
