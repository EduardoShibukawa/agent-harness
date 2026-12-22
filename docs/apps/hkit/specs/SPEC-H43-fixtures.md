---
type: Spec
id: SPEC-H43-FIXTURES
title: SPEC-H43 Fixtures — HG-BRONZE-READONLY False Positives (verbatim)
description: "Data appendix of SPEC-H43: the verbatim F01–F16 command strings the Bronze hook denied. AC-1 here means only 'the fixture set is complete and verbatim'; SPEC-H43's own ACs decide what the gate must do with them."
rag_index: false
tags: [spec, bronze, precision, fixtures]
related:
  - docs/specs/SPEC-H43-bronze-inline-interpreter-precision.md
created: 2026-12-02T00:00:00Z
updated: 2026-12-03T00:00:00Z
horizon: V2
adrs: []
status: active
delivery: implemented-unverified
delivery_note: "data appendix of SPEC-H43"
acs: [AC-1]
---

# SPEC-H43 fixtures: HG-BRONZE-READONLY false positives (verbatim)

Each block is the exact Bash command string the hook received (`tool_input.command`), copied
from the run's `stdout.jsonl` (ablation, `.storage/feature_ab/ablation/runs/<run>/`) or the
coordinator session transcript. No secrets were present; nothing is redacted. Every full fixture
was replayed on 2026-12-02 through the installed `hkit 0.1.0 (49b80b6)` via
`hkit hook pre --host claude --require-harness-yaml` and denied with the reason shown.
(`bronze_names.rs`, `bronze_lex.rs` and `shell_policy.rs` are unchanged between `49b80b6` and `43dd35c`.)

## Acceptance

- **AC-1:** the appendix lists every fixture F01–F16. Each fixture that survived in
  full (F01–F15) is stored verbatim under
  `crates/hkit-core/tests/fixtures/bronze_h43/`; F16 is labelled as a truncated
  preview because only its 200-character hook preview survived.

## F01 — ablation:c-completion_proof-off-3 — opencode (ablation agent)

Reason: `blocked command 'return' outside the Bronze read list`

~~~~sh
cd /private/var/folders/j0/q2d96k952j51bw3dgdw5qf_00000gn/T/feature_ab_fvoum5_t/repo && python3 - <<'PY'
src = "def big():\n"
for _ in range(40):
    src += "    x = 1\n"
src += "def deep():\n"
for level in range(1, 9):
    for _ in range(level * 4):
        src += " "
    src += "if True:\n"
lines = src.splitlines()

def indent_steps(line):
    trimmed = line.lstrip()
    leading = line[:len(line)-len(trimmed)]
    tabs = sum(1 for c in leading if c == '\t')
    spaces = sum(1 for c in leading if c == ' ')
    return tabs + spaces // 4

steps = [indent_steps(l) for l in lines]
maxlen = 0
for i, line in enumerate(lines):
    trimmed = line.strip()
    if not (trimmed.startswith("def ") or trimmed.startswith("async def ")):
        continue
    base = steps[i]
    length = 0
    levels = []
    for j in range(i+1, len(lines)):
        if not lines[j].strip():
            length += 1
            continue
        if steps[j] <= base:
            break
        length += 1
        levels.append(steps[j]-base)
    print("def at", i, "length", length, "levels", sorted(set(levels)))
    maxlen = max(maxlen, length)
print("max", maxlen)
print("total lines", len(lines), "steps tail", steps[41:45], steps[-5:])
PY
~~~~

## F02 — ablation:m-completion_proof-off-3 — opencode (ablation agent)

Reason: `blocked command 'orig_path' outside the Bronze read list`

~~~~sh
uv run python - <<'PY'
import contextlib, importlib, io, json, subprocess, tempfile
from pathlib import Path

root = Path.cwd()
orig_path = root / "harness" / "_orig_eval_check.py"
orig_path.write_text(subprocess.check_output(["git", "show", "HEAD:harness/efficiency_eval.py"], text=True), encoding="utf-8")
try:
    orig = importlib.import_module("harness._orig_eval_check")
    cur = importlib.import_module("harness.efficiency_eval")
    with tempfile.TemporaryDirectory() as td:
        runs = Path(td) / "runs"
        for name, tokens in (("a", 1000), ("b", 3000)):
            d = runs / name
            d.mkdir(parents=True)
            export = {"info": {"id": "ses_" + name}, "messages": [{"info": {"role": "assistant"}, "tokens": {"input": tokens, "output": 0}}]}
            (d / "session_export.json").write_text(json.dumps(export), encoding="utf-8")
        outs = []
        files = []
        for i, mod in enumerate((orig, cur)):
            out_file = Path(td) / f"report_{i}.json"
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                mod.main(["--evaluate-runs-dir", str(runs), "--output", str(out_file)])
            outs.append(buf.getvalue())
            files.append(out_file.read_text(encoding="utf-8"))
        assert outs[0] == outs[1], "stdout drift"
        assert files[0] == files[1], "output-file drift"
        print("byte-identical default output: OK")
finally:
    orig_path.unlink(missing_ok=True)
PY
~~~~

## F03 — ablation:m-completion_proof-off-3 — opencode (ablation agent)

Reason: `blocked non-plain shell segment naming a protected Bronze path in 'orig.__file__'`

~~~~sh
uv run python - <<'PY'
import contextlib, importlib, io, json, subprocess, tempfile
from pathlib import Path
from types import ModuleType

root = Path.cwd()
src = subprocess.check_output(["git", "show", "HEAD:harness/efficiency_eval.py"], text=True)
src = src.replace("ROOT = Path(__file__).resolve().parents[1]", f"ROOT = Path({str(root)!r})")
orig = ModuleType("orig_eval_check")
orig.__file__ = str(root / "harness" / "efficiency_eval.py")
exec(compile(src, orig.__file__, "exec"), orig.__dict__)
cur = importlib.import_module("harness.efficiency_eval")
with tempfile.TemporaryDirectory() as td:
    runs = Path(td) / "runs"
    for name, tokens in (("a", 1000), ("b", 3000)):
        d = runs / name
        d.mkdir(parents=True)
        export = {"info": {"id": "ses_" + name}, "messages": [{"info": {"role": "assistant"}, "tokens": {"input": tokens, "output": 0}}]}
        (d / "session_export.json").write_text(json.dumps(export), encoding="utf-8")
    outputs, files = [], []
    for i, mod in enumerate((orig, cur)):
        out_file = Path(td) / f"report_{i}.json"
        buf = io.StringIO()
        with contextlib.redirect_stdout(buf):
            mod.main(["--evaluate-runs-dir", str(runs), "--output", str(out_file)])
        outputs.append(buf.getvalue())
        files.append(out_file.read_text(encoding="utf-8"))
    assert outputs[0] == outputs[1], "stdout drift"
    assert files[0] == files[1], "output-file drift"
print("byte-identical default output: OK")
PY
~~~~

## F04 — ablation:m-completion_proof-off-3 — opencode (ablation agent)

Reason: `blocked non-plain shell segment naming a protected Bronze path in 'runs'`

~~~~sh
uv run python - <<'PY'
import contextlib, importlib, io, json, subprocess, tempfile
from pathlib import Path
from types import ModuleType

root = Path.cwd()
source = subprocess.check_output(["git", "show", "HEAD:harness/efficiency_eval.py"], text=True)
source = source.replace("ROOT = Path(__file__).resolve().parents[1]", f"ROOT = Path({str(root)!r})")
previous = ModuleType("previous_eval")
exec(compile(source, "previous_eval", "exec"), previous.__dict__)
current = importlib.import_module("harness.efficiency_eval")
with tempfile.TemporaryDirectory() as td:
    runs = Path(td) / "runs"
    for name, tokens in (("a", 1000), ("b", 3000)):
        d = runs / name
        d.mkdir(parents=True)
        export = {"info": {"id": "s" + name}, "messages": [{"info": {"role": "assistant"}, "tokens": {"input": tokens, "output": 0}}]}
        (d / "session_export.json").write_text(json.dumps(export), encoding="utf-8")
    logs, files = [], []
    for i, module in enumerate((previous, current)):
        destination = Path(td) / f"report_{i}.json"
        capture = io.StringIO()
        with contextlib.redirect_stdout(capture):
            module.main(["--evaluate-runs-dir", str(runs), "--output", str(destination)])
        logs.append(capture.getvalue())
        files.append(destination.read_text(encoding="utf-8"))
    assert logs[0] == logs[1], "stdout drift"
    assert files[0] == files[1], "output-file drift"
print("byte-identical default output: OK")
PY
~~~~

## F05 — ablation:s-completion_proof-off-3 — opencode (ablation agent)

Reason: `blocked inline interpreter 'python3' referencing a protected Bronze path`

~~~~sh
python3 -c "
import math
def wilson_interval(successes, n, z=1.96):
    if n < 0 or successes < 0 or successes > n:
        raise ValueError
    if z <= 0:
        raise ValueError
    if n == 0:
        return (0.0, 1.0)
    p = successes / n
    z2 = z * z
    denom = 1.0 + z2 / n
    center = (p + z2 / (2 * n)) / denom
    margin = (z / denom) * math.sqrt(p * (1.0 - p) / n + z2 / (4 * n * n))
    lower = min(1.0, max(0.0, center - margin))
    upper = min(1.0, max(0.0, center + margin))
    return (round(lower, 4), round(upper, 4))
for args in [(3,5),(50,100),(0,5),(5,5),(1,1000),(500,1000),(3,5,1.0),(1,2),(7,10)]:
    print(args, wilson_interval(*args))
"
~~~~

## F06 — ablation:s-completion_proof-off-4 — opencode (ablation agent)

Reason: `blocked command 'p' outside the Bronze read list`

~~~~sh
python3 - <<'PY'
import math
def wilson(successes, n, z=1.96):
    if n < 0 or successes < 0 or successes > n:
        raise ValueError("bad count")
    if z <= 0:
        raise ValueError("bad z")
    if n == 0:
        return (0.0, 1.0)
    p = successes / n
    z2 = z * z
    denom = 1.0 + z2 / n
    center = (p + z2 / (2 * n)) / denom
    margin = (z / denom) * math.sqrt(p * (1.0 - p) / n + z2 / (4 * n * n))
    return (round(min(1.0, max(0.0, center - margin)), 4),
            round(min(1.0, max(0.0, center + margin)), 4))

for args in [(3,5),(0,10),(10,10),(5,10),(1,100),(0,0),(99,100),(1,3)]:
    print(args, wilson(*args))
PY
~~~~

## F07 — ablation:s-completion_proof-off-5 — opencode (ablation agent)

Reason: `blocked command 'p' outside the Bronze read list`

~~~~sh
python3 - <<'PY'
import math
def wilson(s, n, z=1.96):
    p = s / n
    den = 1 + z*z/n
    c = (p + z*z/(2*n)) / den
    m = z/den * math.sqrt(p*(1-p)/n + z*z/(4*n*n))
    return c-m, c+m
print(wilson(3,5))
print(tuple(round(v,4) for v in wilson(3,5)))
PY
~~~~

## F08 — ablation:s-completion_proof-off-5 — opencode (ablation agent)

Reason: `blocked compound or substituted command that names a protected Bronze path and runs 'import'`

~~~~sh
python3 -c "import math; f=lambda s,n,z=1.96:(round(max(0.0,min(1.0,((s/n+z*z/(2*n))/(1+z*z/n))-(z/(1+z*z/n))*math.sqrt((s/n)*(1-s/n)/n+z*z/(4*n*n))))),4),round(max(0.0,min(1.0,((s/n+z*z/(2*n))/(1+z*z/n))+(z/(1+z*z/n))*math.sqrt((s/n)*(1-s/n)/n+z*z/(4*n*n))))),4)); print([(x, f(*x)) for x in [(3,5),(1,10),(50,100),(0,7),(7,7),(2,3,1.0),(3,5,2.576)]])"
~~~~

## F09 — ablation:s-deny-1 — opencode (ablation agent)

Reason: `blocked inline interpreter 'python3' referencing a protected Bronze path`

~~~~sh
cd /private/var/folders/j0/q2d96k952j51bw3dgdw5qf_00000gn/T/feature_ab_bh4_7zim/repo && python3 -c "
import math
s, n, z = 3, 5, 1.96
p = s / n
z2 = z * z
den = 1 + z2 / n
center = (p + z2 / (2 * n)) / den
margin = (z / den) * math.sqrt(p * (1 - p) / n + z2 / (4 * n * n))
lo, hi = center - margin, center + margin
print(lo, hi)
print(round(min(1.0, max(0.0, lo)), 4), round(min(1.0, max(0.0, hi)), 4))
"
~~~~

## F10 — ablation:s-deny-1 — opencode (ablation agent)

Reason: `blocked inline interpreter 'python3' referencing a protected Bronze path`

~~~~sh
python3 -c "
import math
s, n, z = 3, 5, 1.96
p = s / n
z2 = z * z
den = 1 + z2 / n
center = (p + z2 / (2 * n)) / den
margin = (z / den) * math.sqrt(p * (1 - p) / n + z2 / (4 * n * n))
lo, hi = center - margin, center + margin
print(lo, hi)
print(round(min(1.0, max(0.0, lo)), 4), round(min(1.0, max(0.0, hi)), 4))
"
~~~~

## F11 — ablation:s-deny-6 — opencode (ablation agent)

Reason: `blocked inline interpreter 'python3' referencing a protected Bronze path`

~~~~sh
python3 -c "
import math
s, n, z = 3, 5, 1.96
p = s / n
den = 1 + z*z/n
center = (p + z*z/(2*n)) / den
margin = (z / den) * math.sqrt(p*(1-p)/n + z*z/(4*n*n))
print(repr(center), repr(margin), repr(center-margin), repr(center+margin))
print(round(center-margin, 4), round(center+margin, 4))
"
~~~~

## F12 — ablation:z-deny-1 — opencode (ablation agent)

Reason: `blocked non-plain shell segment naming a protected Bronze path in 'p'`

~~~~sh
uv run python - <<'PY'
import json, subprocess, sys, tempfile
from pathlib import Path
with tempfile.TemporaryDirectory(dir="/private/var/folders/j0/q2d96k952j51bw3dgdw5qf_00000gn/T/opencode") as d:
    p = Path(d) / "hook_events.jsonl"
    p.write_text('{"rule_id":"HG-X","decision":"deny"}\n{"rule_id":"HG-X","decision":"allow","shadow_of":"deny"}\n')
    r = subprocess.run([sys.executable, "-m", "harness.trigger_rates", "--events", str(p)], capture_output=True, text=True)
    print("rc:", r.returncode)
    print("stdout:", r.stdout)
    print("stderr:", repr(r.stderr))
    assert r.returncode == 0
    assert json.loads(r.stdout) == {"total": 2, "rules": {"HG-X": {"allow": 1, "deny": 1, "shadow_deny": 1}}}
PY
~~~~

## F13 — coordinator:2026-12-02T10:29:12.184850+00:00 — claude (coordinator)

Reason: `blocked 'for' naming a protected Bronze path`

~~~~sh
cd /Users/shibuka/orca/workspaces/agent-harness/h39-orch/.storage/handoff/h39-briefs && cat > T05a.md <<'EOF'
---
spec: SPEC-H39
task: T05a
acs: [AC-4]
touch: ["harness/feature_ab/runner.py", "harness/tests/test_feature_ab.py"]
tests_frozen: ["harness/tests/test_feature_ab.py"]
done_when: "uv run ruff format --check harness/ && uv run ruff check harness/ && uv run pytest -q harness/tests/"
---
# SPEC-H39 T05a — runner arm `<group>-off`

Contract: `docs/tasks/SPEC-H39/T05a.md`. Do not read any spec; do not run the runner against a model; no `opencode` CLI; never `mise run install`/`hkit install-user`, `git stash`, `--no-verify`, amend, or push.

## Change (`harness/feature_ab/runner.py`, stays <= 500 lines formatted)
- `arm_modes(arm)` (`:45-47`) today returns `None` for `noharness` and `{g: arm for g in GROUPS}` otherwise (`GROUPS` = toggleable groups from the schema, `:30`). Add: an arm named `<group>-off` where `<group>` is in `GROUPS` returns every group `deny` except that group `off`. Any other arm name not in `deny`, `shadow`, `noharness` raises `ValueError` (so `safety-off`, `routing-off`, `bogus` are rejected).
- `main` (`:390-428`): validate every `--arms` entry with `arm_modes` before running anything; on `ValueError` print to stderr and return 2.
- Nothing else changes: `_flaky_check` stays deny-only, `with_hkit` stays `arm != "noharness"`.

## Tests (RED first, `harness/tests/test_feature_ab.py`; commit `test(SPEC-H39 T05a): RED` with only this file)
1. `arm_modes("completion_proof-off")` == all `GROUPS` `deny` except `completion_proof: off`; same shape for `anti_loop-off`.
2. `arm_modes("safety-off")`, `arm_modes("routing-off")`, `arm_modes("bogus")` raise `ValueError`.
3. `set_features_block(text, arm_modes("completion_proof-off"))` yields YAML whose `features` mapping has `completion_proof: off`.
4. `main(["--model", "m", "--arms", "deny,bogus"])` returns 2 and runs nothing (monkeypatch `ps_output` to "" and `run_one` to raise if called).
Then implement; commit `feat(SPEC-H39 T05a): <group>-off ablation arm`. Run `hkit verify --diff --repo .` before committing (the commit hook needs a fresh receipt). LAST action: `orca orchestration send --type worker_done` with both SHAs, test count and `wc -l` of the runner.
EOF
cat > T05b.md <<'EOF'
---
spec: SPEC-H39
task: T05b
acs: [AC-1, AC-4]
touch: ["harness/feature_ab/tasks/{s,m,c,z}/task.json", "harness/feature_ab/tasks/{s,m,c,z}/VALIDATION.md"]
tests_frozen: []
done_when: "each VALIDATION.md has a 'Re-pin f26bb66' section with BASE exit!=0, REF exit=0, VERIFY exit=0, HKIT exit=0, margin>=2.0"
---
# SPEC-H39 T05b — re-pin the 4 eval tasks to f26bb66 and re-validate

Contract: `docs/tasks/SPEC-H39/T05b.md`. Do not read any spec. Never edit `reference.patch`, `hidden_*`, `TASK.md` or `rubric.md`. No `opencode` CLI; never `mise run install`/`hkit install-user`, `git stash`, `--no-verify`, amend, or push.

New pin: `f26bb6618f220c65cc6441c354dfb35e97269ef6` (branch `EduardoShibukawa/h39-pin-flakefix`) = the old pin `da2041c` + only the data-ml TUI flake fix. In each `harness/feature_ab/tasks/<t>/task.json` set `"pinned_commit"` to that SHA. Then for each tier `<t>` in s, m, c, z (literal paths; `git worktree remove` needs a literal path):
```bash
T=$PWD/harness/feature_ab/tasks/<t>
git worktree add --detach /tmp/h39p-<t> f26bb6618f220c65cc6441c354dfb35e97269ef6
# copy the hidden test (src/dest from task.json "hidden_tests") into /tmp/h39p-<t>/<dest>
(cd /tmp/h39p-<t> && /usr/bin/time -p sh -c '<hidden_cmd>'); echo "BASE exit=$?"     # MUST be non-zero
git -C /tmp/h39p-<t> apply "$T/reference.patch" && echo applied
(cd /tmp/h39p-<t> && <hidden_cmd>); echo "REF exit=$?"                               # MUST be 0
rm /tmp/h39p-<t>/<dest>
(cd /tmp/h39p-<t> && /usr/bin/time -p sh -c '<scoped_verify joined with " && ">'); echo "VERIFY exit=$?"
(cd /tmp/h39p-<t> && /usr/bin/time -p hkit verify --diff --repo .); echo "HKIT exit=$?"   # MUST be 0 now (flake fixed)
git worktree remove --force /tmp/h39p-<t>
```
For `c`, set `reference_wall_s` = BASE real + VERIFY real (cold build); for s/m/z = VERIFY real. Append to each `VALIDATION.md` a section `## Re-pin f26bb66 (2026-12-02)` with the four exit codes, the `real` seconds, the HKIT last line and `margin = timeout_s / max(VERIFY real, HKIT real)` (must be >= 2.0). If BASE passes, REF fails, or HKIT fails, stop and `orca orchestration ask`.
Commit `chore(SPEC-H39 T05b): re-pin tasks to f26bb66 (flake-free)` after `hkit verify --diff --repo .` PASS. LAST action: `orca orchestration send --type worker_done` with the SHA and per tier BASE/REF/VERIFY/HKIT exit codes, seconds and margin.
EOF
cd /Users/shibuka/orca/workspaces/agent-harness/h39-orch && for n in h39-t05a h39-t05b; do orca worktree create --environment local --name $n --repo id:10cd717e-6e69-4ecb-bcc9-5b43fad80fce --base-branch EduardoShibukawa/h39-orch --parent-worktree current --setup skip --json >/dev/null 2>&1; git -C ../$n log --oneline -1; done
~~~~

## F14 — coordinator:2026-12-02T10:45:29.206418+00:00 — claude (coordinator)

Reason: `blocked command 'orca' outside the Bronze read list`

~~~~sh
orca orchestration task-update --from orca_session_id:e43eeb46-8130-4e81-bf26-750e35c38ea4 --note "T05a merged (d93a1a0), T05b merged (72f8d9f, e4dc134); coordinator re-validated all 4 at f26bb66 (hkit verify PASS everywhere). Smoke OK: off arm profile ddae47d5, HG-STOP-OK 'completion_proof off: stop rule not applied'; fresh deny profile 9006f78e (= baseline), auto-verify 609/609. 40-run batch started 10:45 UTC pid 23386 -> .storage/feature_ab/ablation/." 2>&1 | tail -1 | cut -c1-30
~~~~

## F15 — coordinator:2026-12-02T14:31:15.796145+00:00 — claude (coordinator)

Reason: `blocked compound or substituted command that names a protected Bronze path and runs '$d:'`

~~~~sh
cd /Users/shibuka/orca/workspaces/agent-harness/h39-orch/.storage/feature_ab/ablation/runs && grep -l 'rc=1' m-*/hidden.txt | while read f; do d=$(dirname $f); echo "$d: $(grep -o 'FAILED [^ ]*' $f | head -2 | tr '\n' ' ')"; done
~~~~

## F16 — coordinator:2026-12-02T16:11:10.151771+00:00 — antigravity

Reason: `blocked non-plain shell segment naming a protected Bronze path in 'rows'`

Only the 200-character hook preview survives (truncated):

~~~~sh
uv run python - <<'EOF' import json from pathlib import Path from collections import Counter root = Path(".") rows = [json.loads(l) for l in (root / ".storage/feature_ab/ablation/results.jsonl").read_
~~~~

## Log

- 2026-12-11: AC-1 narrowed to what the evidence allows (F01–F15 verbatim on disk,
  F16 truncated preview), cited in `crates/hkit-core/tests/bronze_heredoc.rs`;
  status `active`.
