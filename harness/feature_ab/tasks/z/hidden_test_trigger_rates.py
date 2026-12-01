"""Hidden oracle for the hook event trigger-rate summarizer."""

from __future__ import annotations

import json
import random
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))

from harness import trigger_rates


def _write_events(tmp_path: Path, lines: list[str], name: str = "events.jsonl") -> Path:
    path = tmp_path / name
    path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    return path


def test_example_from_task(tmp_path: Path) -> None:
    path = _write_events(
        tmp_path,
        [
            '{"rule_id":"HG-X","decision":"deny"}',
            '{"rule_id":"HG-X","decision":"allow","shadow_of":"deny"}',
        ],
    )
    assert trigger_rates.trigger_rates(trigger_rates.load_events(path)) == {
        "total": 2,
        "rules": {"HG-X": {"allow": 1, "deny": 1, "shadow_deny": 1}},
    }


def test_multiple_rules_and_files_merged(tmp_path: Path) -> None:
    first = _write_events(
        tmp_path,
        ['{"rule_id":"HG-A","decision":"allow"}', '{"rule_id":"HG-B","decision":"deny"}'],
        "first.jsonl",
    )
    second = _write_events(
        tmp_path,
        ['{"rule_id":"HG-A","decision":"deny","shadow_of":"deny"}'],
        "second.jsonl",
    )
    events = trigger_rates.load_events(first) + trigger_rates.load_events(second)
    assert trigger_rates.trigger_rates(events) == {
        "total": 3,
        "rules": {
            "HG-A": {"allow": 1, "deny": 1, "shadow_deny": 1},
            "HG-B": {"allow": 0, "deny": 1, "shadow_deny": 0},
        },
    }


def test_blank_lines_skipped(tmp_path: Path) -> None:
    path = _write_events(
        tmp_path,
        [
            "",
            '{"rule_id":"HG-X","decision":"allow"}',
            "",
            '{"rule_id":"HG-X","decision":"deny"}',
            "",
        ],
    )
    assert trigger_rates.load_events(path) == [
        {"rule_id": "HG-X", "decision": "allow"},
        {"rule_id": "HG-X", "decision": "deny"},
    ]


def test_shadow_of_null_not_counted(tmp_path: Path) -> None:
    path = _write_events(
        tmp_path,
        [
            '{"rule_id":"HG-X","decision":"allow","shadow_of":null}',
            '{"rule_id":"HG-Y","decision":"deny","shadow_of":"allow"}',
        ],
    )
    assert trigger_rates.trigger_rates(trigger_rates.load_events(path)) == {
        "total": 2,
        "rules": {
            "HG-X": {"allow": 1, "deny": 0, "shadow_deny": 0},
            "HG-Y": {"allow": 0, "deny": 1, "shadow_deny": 0},
        },
    }


def test_invalid_json_on_line_three_reports_line_number(tmp_path: Path) -> None:
    path = _write_events(
        tmp_path,
        [
            '{"rule_id":"HG-X","decision":"allow"}',
            '{"rule_id":"HG-X","decision":"deny"}',
            "{not json}",
        ],
    )
    with pytest.raises(ValueError, match=r"line 3"):
        trigger_rates.load_events(path)


def test_non_object_line_rejected(tmp_path: Path) -> None:
    path = _write_events(tmp_path, ["[1]"])
    with pytest.raises(ValueError, match=r"line 1"):
        trigger_rates.load_events(path)


def test_missing_decision_rejected(tmp_path: Path) -> None:
    path = _write_events(tmp_path, ['{"rule_id":"HG-X"}'])
    with pytest.raises(ValueError):
        trigger_rates.trigger_rates(trigger_rates.load_events(path))


def test_main_missing_file_returns_two(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    code = trigger_rates.main(["--events", str(tmp_path / "missing.jsonl")])
    captured = capsys.readouterr()
    assert code == 2
    assert captured.out == ""
    assert captured.err.strip() != ""


def test_main_merges_files(tmp_path: Path, capsys: pytest.CaptureFixture[str]) -> None:
    first = _write_events(tmp_path, ['{"rule_id":"HG-X","decision":"deny"}'], "a.jsonl")
    second = _write_events(tmp_path, ['{"rule_id":"HG-X","decision":"allow","shadow_of":"deny"}'], "b.jsonl")
    code = trigger_rates.main(["--events", str(first), "--events", str(second)])
    captured = capsys.readouterr()
    assert code == 0
    assert json.loads(captured.out) == {
        "total": 2,
        "rules": {"HG-X": {"allow": 1, "deny": 1, "shadow_deny": 1}},
    }


def test_readme_documents_module() -> None:
    assert "trigger_rates.py" in (ROOT / "harness" / "README.md").read_text(encoding="utf-8")


def test_random_events_total_is_sum_of_rules() -> None:
    rng = random.Random(42)
    events: list[dict] = []
    for _ in range(100):
        event: dict = {"rule_id": f"HG-{rng.randrange(5)}", "decision": rng.choice(["allow", "deny"])}
        if rng.random() < 0.5:
            event["shadow_of"] = rng.choice(["allow", "deny"])
        events.append(event)
    result = trigger_rates.trigger_rates(events)
    assert result["total"] == 100
    assert sum(rule["allow"] + rule["deny"] for rule in result["rules"].values()) == result["total"]
