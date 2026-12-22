---
kind: spec
id: AH-I003-S02
intent: AH-I003
milestone: B1
title: "UX recipe with a real page (H66 T06)"
state: draft
priority: 3
depends_on: [AH-I003-S01]
needs_mac: false
draft: S02-ux-recipe.draft.md
source: docs/apps/hkit/specs/SPEC-H66-acceptance-criteria-and-verification-recipes.md
approval:
  by: null
  at: null
  spec_hash: null
  evidence: null
  quote: null
pr: null
updated: 2026-12-22
---

# AH-I003-S02 — UX recipe with a real page (H66 T06)

> **DRAFT, awaiting owner approval.** Nothing here runs until the owner approves this SPEC by id.
> Product contract: [`SPEC-H66-acceptance-criteria-and-verification-recipes`](../../docs/apps/hkit/specs/SPEC-H66-acceptance-criteria-and-verification-recipes.md). This file does not repeat it; it adds only the gap,
> the slices and the gates.

## Why

Closes AC-6 of SPEC-H66 with a real screenshot instead of a fixture.

## Current state (evidence)

- `verify_ui()` in `data-ml/src/hkit_data/verify_ui.py` checks one trace, one snapshot and one pair of screenshots. It has no notion of a journey or of a step that was not visited.
- Called with no input at all it answers PASS, with only the info finding `HG-UI-FIELDS-MISSING` (run on 2026-12-22).
- A snapshot without the `axe_violations` key passes the accessibility rule: a missing result looks like a clean one.
- A failed judge can only add a finding; it cannot turn a failed check into a pass. That part needs no change.
- `data-ml` has no browser dependency and no workflow installs a browser. With Playwright and axe added for one run, a real page gave a screenshot that `read_png` opens and an axe result, in 4 seconds.
- `verify_ui.py` has 694 lines, near the 750 limit, so new code goes to a new module.

## Scope

In:
- `python -m hkit_data.verify_ui_journey --journey <file> --evidence <dir> [--capture] [--out <report>]`.
- `journey.json`: `name`, `page` (path of a local HTML file, relative to the journey file) and an ordered list `steps`. A step has a unique `name` and an optional `click` (CSS selector). Step names are plain file names; another shape is an error.
- The evidence directory has `<step>.png` and `<step>.json` per step. The JSON is the snapshot format of `verify_ui`.
- The check runs `verify_ui()` on each step and adds three rules. An empty journey fails. A step without a readable PNG fails. A step whose snapshot is missing, or has no `axe_violations` list, fails; an empty list is a valid result. Every finding carries the step name.
- The result is one `verify_report`, checked against its schema, with the exit codes of `verify_ui`.
- `--capture` first deletes the old evidence of the listed steps. Then it opens the page in Chromium, does the steps in order and writes the evidence. Playwright is imported only there. A missing package or browser exits 2 with the reason; it is never a skip.
- The snapshot lists the leaf elements, because nested boxes would trigger `HG-UI-AABB-COLLISION`. An element that has an `id` and children is listed with size zero, so that anchors to it still resolve.
- `playwright` and `axe-playwright-python` go to a separate dependency group `ui`, which a normal `uv run` does not install.

Out:
- A browser in the normal test suite or a live service in CI (non-goal of H66 T06). The boundary check is a separate command.
- Remote pages, a web UI for the Workshop, video, and calibration of the visual judge. SPEC-H66 AC-6 therefore stays partly open.
- Proof that the evidence belongs to the current page when `--capture` is not used.

## Done when

- [ ] **AC-1** A step without a PNG, with an unreadable PNG, without a snapshot, or without an axe result fails, and the finding has the step name. The same journey with complete evidence passes.
- [ ] **AC-2** An empty journey fails.
- [ ] **AC-3** `--capture` without the browser package exits 2 with a reason and leaves no old evidence behind.
- [ ] **BC** Boundary check: a real browser runs a two-step journey on a local page, and removing one screenshot fails it.

## Verifier

Run from the repo root in bash. Every command must exit 0. A missing file, a test that did not
run, a skipped test or a failed command hidden by a pipe is a failure.

```sh
set -euo pipefail
export TMPDIR; TMPDIR=$(mktemp -d /tmp/ah.XXXXXX)   # private and short
cd data-ml
# ran <AC> <case>: exits 0, and the test whose name has <case> ran and passed
ran() { uv run pytest -q -rA tests/test_verify_ui_journey.py 2>&1 | tee "$TMPDIR/$1.log"
  grep -Eq "^PASSED .*::test_AH_I003_S02_$1_$2( |\[|$)" "$TMPDIR/$1.log"; }
for c in complete no_png bad_png no_snapshot no_axe; do ran AC_1 $c; done
ran AC_2 empty_journey
ran AC_3 no_browser
# verify_ui still behaves as before
uv run pytest -q tests/test_verify_ui.py

# BC: a real browser. On a machine without it: uv run --group ui playwright install chromium
W="$TMPDIR/ui"; mkdir "$W"
cat > "$W/page.html" <<'EOF'
<!doctype html>
<html lang="en"><head><title>Boundary check</title></head><body><main>
<h1>Form</h1><button id="send" onclick="document.getElementById('out').textContent='Saved'">Send</button>
<p id="out">Waiting</p></main></body></html>
EOF
echo '{"name":"send form","page":"page.html","steps":[{"name":"open"},{"name":"sent","click":"#send"}]}' > "$W/journey.json"
check() { uv run --group ui python -m hkit_data.verify_ui_journey --journey "$W/journey.json" --evidence "$W/ev" --out "$W/report.json" "$@"; }
check --capture
jq -e '.verdict == "PASS"' "$W/report.json"
test -s "$W/ev/open.png"; test -s "$W/ev/sent.png"
# the click really happened, and axe really answered
jq -e '[.elements[].text] | index("Waiting") != null' "$W/ev/open.json"
jq -e '([.elements[].text] | index("Saved") != null) and (.axe_violations | type == "array")' "$W/ev/sent.json"
# one screenshot removed: exit 1, and the step is named
rm "$W/ev/sent.png"
rc=0; check || rc=$?
test "$rc" -eq 1
jq -e '.verdict == "FAIL" and any(.findings[]; .severity == "error" and (tostring | test("sent")))' "$W/report.json"
```

## Gates

| Gate | Command or job | Where | Passes when |
|---|---|---|---|
| AC verifier | block above, AC lines | cloud | every command exits 0 |
| Boundary check | block above, `BC` line | cloud | the captured journey passes; with one screenshot removed it fails by step name |
| Repo gate | `hkit verify --diff --ratchet --layer all --repo .` | cloud | PASS, receipt bound to the final tree |
| PR CI | all PR checks on the head SHA | cloud | green, or the same check also fails on `main` |

## Size and risk

- Risk class: **high**.
- 2 slice(s), the largest about 200 diff lines (limit 300, tests included). A slice that grows past 300 is split, not squeezed.

Touch files:

- `data-ml/src/hkit_data/verify_ui_journey.py`
- `data-ml/tests/test_verify_ui_journey.py`
- `data-ml/pyproject.toml`
- `data-ml/uv.lock`

## Verifier requirements (lessons L1-L15)

| Lesson | Requirement in this SPEC |
|---|---|
| L1, L12 test names | Each AC has a test named `test_AH_I003_S02_AC_n_...`, and the verifier proves that it ran and passed. A name in a comment, a skipped test or zero matches does not count. |
| L2 parallel runs | The verifier exports one private, short `TMPDIR`; no fixed `/tmp` path in new code or tests. |
| L3 judge limits | One judge call per slice, with the cumulative brief; no JEV verdict means escalate, never pass. |
| L4 real boundary | The `BC` line is mandatory; green tests with fakes do not replace it. |
| L5 retries | After two failed rounds with different causes: a fresh worker, a different free model, only the leftovers; then `blocked`. |
| L6 after merge | Check CI and the tree of `main` after the merge, not only the PR. |
| L7 delivery | Only the tracked worker or executor round delivers; no dependency on side sessions. |
| L8 hooks | Write files with the file tool; keep shell commands simple; never bypass a hook. |
| L9 timeouts | Before a local model takes a slice, time one small real slice and size the runner timeout from it. |
| L11 exit codes | `pipefail` is on; no gate is piped into `tail`. |
| L15 judge runs | The judge runs with the hkit stop gate off, in a checkout where it cannot overwrite verdicts or baselines. |

## Risks and rollback

- The browser is an extra download, only for the `ui` group. Without it the boundary check fails; it does not skip.
- Slice 2 changes the lock file. Its generated lines are not counted in the size.
- S01 lists the `ux` recipe with fixtures. This SPEC does not change that row.
- Additive change; revert the PR to roll back.

## Questions for the owner

No open question. The SPEC still needs the owner's approval.
