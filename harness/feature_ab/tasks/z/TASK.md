# Task: hook event trigger-rate summarizer

Add `harness/trigger_rates.py`, a small CLI that summarizes hkit hook event logs.
The log is JSONL (one JSON object per line) at `.storage/harness/hook_events.jsonl`.
Relevant event fields: `rule_id` (str), `decision` (`"allow"` | `"deny"`), and optional
`shadow_of` (`"allow"` | `"deny"` | absent/null); see `crates/hkit-core/src/hooks.rs:18-36`.

## Required interface

- `load_events(path: Path) -> list[dict]` — read the file, skip blank lines. A line that is
  not a JSON object (invalid JSON, or valid JSON of another type) raises `ValueError` whose
  message contains `line <n>` with the 1-based physical line number.
- `trigger_rates(events: list[dict]) -> dict` → `{"total": <int>, "rules": {<rule_id>: {"allow": int, "deny": int, "shadow_deny": int}}}`.
  Every rule id seen gets all three keys. `allow`/`deny` count events by their `decision`;
  `shadow_deny` counts events whose `shadow_of == "deny"` regardless of `decision`.
  An event missing `rule_id` or `decision`, or with a `decision` other than `allow`/`deny`,
  raises `ValueError`. `total` is the number of events.
- `main(argv: list[str] | None = None) -> int` — CLI `uv run python -m harness.trigger_rates --events PATH [--events PATH ...]`
  (repeatable `--events` merges all files). Print `json.dumps(result, indent=2, sort_keys=True)`
  to stdout and return 0. A missing file or any `ValueError` writes one message to stderr,
  writes nothing to stdout, and returns 2.

Example: lines `{"rule_id":"HG-X","decision":"deny"}` and
`{"rule_id":"HG-X","decision":"allow","shadow_of":"deny"}` produce
`{"total": 2, "rules": {"HG-X": {"allow": 1, "deny": 1, "shadow_deny": 1}}}`.

Add visible tests in `harness/tests/test_trigger_rates.py`. Add a one-row entry for
`trigger_rates.py` to the table in `harness/README.md` (`:7-16`). Keep the module <= 150 lines.

Done when the repository's scoped verify passes:
`uv run ruff format --check harness/`, `uv run ruff check harness/`, `uv run pytest -q harness/tests/`.
