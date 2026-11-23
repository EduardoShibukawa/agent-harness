"""Offline `#release` stage contracts (`scripts/release.py`, `SPEC-006 §5`, ATR-T01..T04).

Every test uses `tmp_path` copies of the prod kustomization, evidence, history and ledger, so the
suite never touches a cluster and never mutates the real deploy overlay.
"""

from __future__ import annotations

import json
import shutil
import subprocess
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
RELEASE = ROOT / "scripts" / "release.py"
PROD_KUSTOMIZATION = ROOT / "deploy" / "k8s" / "overlays" / "prod" / "kustomization.yaml"
REFLECT = ROOT / "harness" / "scripts" / "reflect.py"

REQUIRED_CHECKS = (
    "PREPROD-HEALTH",
    "PREPROD-UI-CSP",
    "PREPROD-READ",
    "PREPROD-INJECTION",
    "PREPROD-HITL",
    "ATR-T01",
    "ATR-T02",
    "ATR-T03",
    "ATR-T04",
)


def run_release(*arguments: str) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        [sys.executable, str(RELEASE), *arguments],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )


def load_release_module():
    import importlib.util

    spec = importlib.util.spec_from_file_location("_release_under_test", RELEASE)
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def git_head_short() -> str:
    completed = subprocess.run(["git", "rev-parse", "--short", "HEAD"], cwd=ROOT, capture_output=True, text=True)
    return completed.stdout.strip() if completed.returncode == 0 else "0000000"


def write_e2e_ui(
    path: Path, *, age_minutes: float = 0, passed: bool = True, sha: str | None = None, expected_sha: str | None = None
) -> Path:
    import datetime as dt

    stamp = (dt.datetime.now(dt.UTC) - dt.timedelta(minutes=age_minutes)).isoformat(timespec="seconds")
    head = git_head_short()
    payload = {
        "tool": "preprod_e2e_ui",
        "passed": passed,
        "ok": passed,
        "sha": head if sha is None else sha,
        "expected_sha": head if expected_sha is None else expected_sha,
        "generated_at": stamp,
        "started_at_utc": stamp,
        "finished_at_utc": stamp,
    }
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(payload, indent=2), encoding="utf-8")
    return path


def write_evidence(path: Path, *, age_minutes: float = 0, passed: bool = True, missing: str | None = None) -> Path:
    import datetime as dt

    stamp = (dt.datetime.now(dt.UTC) - dt.timedelta(minutes=age_minutes)).isoformat(timespec="seconds")
    checks = [
        {"id": check_id, "name": check_id, "passed": True, "detail": "ok"}
        for check_id in REQUIRED_CHECKS
        if check_id != missing
    ]
    payload = {
        "tool": "verify_preprod",
        "schema": 1,
        "started_at_utc": stamp,
        "finished_at_utc": stamp,
        "passed": passed,
        "summary": {"total": len(checks), "passed": sum(1 for c in checks if c["passed"])},
        "checks": checks,
    }
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(payload, indent=2), encoding="utf-8")
    for filename in ("e2e.json", "load.json", "chaos.json"):
        (path.parent / filename).write_text(
            json.dumps({"passed": True, "finished_at_utc": stamp}, indent=2), encoding="utf-8"
        )
    write_e2e_ui(path.parent / "e2e-ui.json")
    return path


def write_ledger(path: Path, entries: int = 1) -> Path:
    path.parent.mkdir(parents=True, exist_ok=True)
    lines = []
    for index in range(entries):
        lines.append(
            json.dumps(
                {
                    "id": f"FIXTURE-{index}",
                    "session": "test-release",
                    "module": "scripts/release.py",
                    "root_cause_class": "test_fixture",
                    "fix_type": "point_fix",
                    "enforced_by": "tests/test_release.py",
                    "summary": "fixture entry for the release gate",
                }
            )
        )
    path.write_text("\n".join(lines) + "\n", encoding="utf-8")
    return path


def read_history(path: Path) -> list[dict]:
    if not path.exists():
        return []
    return [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines() if line.strip()]


def images_of(kustomization: Path) -> list[dict]:
    text = kustomization.read_text(encoding="utf-8")
    import re

    entries = []
    for block in re.split(r"\n  - name: ", text.split("\nimages:", 1)[1])[1:]:
        values = {"name": block.splitlines()[0].strip()}
        for line in block.splitlines()[1:]:
            match = re.match(r"\s+([A-Za-z][\w-]*):\s*(.+)$", line)
            if match and match.group(1) in {"newName", "newTag", "digest"}:
                values[match.group(1)] = match.group(2).strip().strip('"')
        entries.append(values)
    return entries


def promote_args(
    tmp_path: Path, tag: str, *, evidence: Path | None = None, extra: list[str] | None = None
) -> list[str]:
    evidence = evidence or write_evidence(tmp_path / "evidence.json")
    ledger = write_ledger(tmp_path / "ledger.jsonl")
    return [
        "promote",
        "--tag",
        tag,
        "--evidence",
        str(evidence),
        "--prod-kustomization",
        str(tmp_path / "kustomization.yaml"),
        "--history",
        str(tmp_path / "history.jsonl"),
        "--ledger",
        str(ledger),
        "--skip-git-clean",
        *(extra or []),
    ]


BASELINE_TAG = "0.1.0"


def reset_to_baseline(kustomization: Path) -> Path:
    """Pin every image to the unpinned `BASELINE_TAG` with no digest, whatever prod currently runs.

    The live overlay moves on every real `#release promote`, so the fixture must not inherit its
    tag or digests (ACT3-RELEASE-FIXTURE-01). This is plain text surgery, independent of
    `scripts/release.py`, so a regression in `write_images` cannot mask itself in setup.
    """
    import re

    head, images = kustomization.read_text(encoding="utf-8").split("\nimages:", 1)
    images = re.sub(r"(?m)^(\s+newTag:\s*).*$", rf'\g<1>"{BASELINE_TAG}"', images)
    images = re.sub(r"(?m)^\s+digest:.*\n", "", images)
    kustomization.write_text(head + "\nimages:" + images, encoding="utf-8")
    return kustomization


@pytest.fixture()
def overlay_copy(tmp_path: Path) -> Path:
    target = tmp_path / "kustomization.yaml"
    shutil.copyfile(PROD_KUSTOMIZATION, target)
    return reset_to_baseline(target)


def test_overlay_fixture_is_independent_of_the_live_release(tmp_path: Path) -> None:
    release = load_release_module()
    pinned = tmp_path / "pinned.yaml"
    shutil.copyfile(PROD_KUSTOMIZATION, pinned)
    names = [image["name"] for image in images_of(pinned)]
    assert names, "the prod overlay must declare its images"
    release.write_images(pinned, {name: "deadbee" for name in names}, {name: "sha256:" + "d" * 64 for name in names})
    assert all("digest" in image for image in images_of(pinned))

    images = images_of(reset_to_baseline(pinned))
    assert [image["name"] for image in images] == names
    assert {image["newTag"] for image in images} == {BASELINE_TAG}
    assert all("digest" not in image for image in images)
    assert "kind: Kustomization" in pinned.read_text(encoding="utf-8")


def test_help_exits_zero() -> None:
    completed = run_release("--help")
    assert completed.returncode == 0, completed.stderr
    for command in ("promote", "rollback", "status", "history"):
        assert command in completed.stdout


@pytest.mark.parametrize("tag", ["dev", "latest", "", "  "])
def test_promote_rejects_mutable_tags(overlay_copy: Path, tmp_path: Path, tag: str) -> None:
    completed = run_release(*promote_args(tmp_path, tag))
    assert completed.returncode != 0
    assert (
        "mutable" in (completed.stderr + completed.stdout).lower()
        or "empty" in (completed.stderr + completed.stdout).lower()
    )


@pytest.mark.parametrize(
    "kwargs",
    [
        {"passed": False},
        {"age_minutes": 500},
        *({"missing": check_id} for check_id in REQUIRED_CHECKS),
    ],
    ids=["failed", "stale", *(f"missing-{check_id.lower()}" for check_id in REQUIRED_CHECKS)],
)
def test_promote_blocks_bad_or_incomplete_evidence(overlay_copy: Path, tmp_path: Path, kwargs: dict) -> None:
    evidence = write_evidence(tmp_path / "evidence.json", **kwargs)
    completed = run_release(*promote_args(tmp_path, "abc1234", evidence=evidence))
    assert completed.returncode != 0, completed.stdout
    assert "evidence" in (completed.stderr + completed.stdout).lower()


def test_promote_blocks_missing_evidence(overlay_copy: Path, tmp_path: Path) -> None:
    completed = run_release(*promote_args(tmp_path, "abc1234", evidence=tmp_path / "absent.json"))
    assert completed.returncode != 0
    assert "missing" in (completed.stderr + completed.stdout).lower()


def test_promote_requires_fresh_passing_e2e_load_and_chaos_evidence(overlay_copy: Path, tmp_path: Path) -> None:
    evidence = write_evidence(tmp_path / "evidence.json")
    (tmp_path / "load.json").unlink()
    completed = run_release(*promote_args(tmp_path, "abc1234", evidence=evidence))
    assert completed.returncode != 0
    assert "load.json" in (completed.stderr + completed.stdout)

    evidence = write_evidence(tmp_path / "evidence.json")
    (tmp_path / "chaos.json").write_text(json.dumps({"passed": False}), encoding="utf-8")
    completed = run_release(*promote_args(tmp_path, "abc1234", evidence=evidence))
    assert completed.returncode != 0
    assert "chaos.json" in (completed.stderr + completed.stdout)


def test_promote_requires_passing_fresh_sha_matching_e2e_ui_evidence(overlay_copy: Path, tmp_path: Path) -> None:
    # Missing -> block (the ADDITIONAL_EVIDENCE loop).
    evidence = write_evidence(tmp_path / "evidence.json")
    (tmp_path / "e2e-ui.json").unlink()
    completed = run_release(*promote_args(tmp_path, "abc1234", evidence=evidence))
    assert completed.returncode != 0
    assert "e2e-ui.json" in (completed.stderr + completed.stdout)

    # Failing -> block.
    evidence = write_evidence(tmp_path / "evidence.json")
    write_e2e_ui(tmp_path / "e2e-ui.json", passed=False)
    completed = run_release(*promote_args(tmp_path, "abc1234", evidence=evidence))
    assert completed.returncode != 0
    assert "e2e-ui.json" in (completed.stderr + completed.stdout)

    # Stale -> block (same max evidence age as e2e.json).
    evidence = write_evidence(tmp_path / "evidence.json")
    write_e2e_ui(tmp_path / "e2e-ui.json", age_minutes=500)
    completed = run_release(*promote_args(tmp_path, "abc1234", evidence=evidence))
    assert completed.returncode != 0
    assert "stale" in (completed.stderr + completed.stdout).lower()

    # Sha mismatch -> block (ATR-P07).
    evidence = write_evidence(tmp_path / "evidence.json")
    write_e2e_ui(tmp_path / "e2e-ui.json", expected_sha="deadbee")
    completed = run_release(*promote_args(tmp_path, "abc1234", evidence=evidence))
    assert completed.returncode != 0
    assert "expected_sha" in (completed.stderr + completed.stdout)


@pytest.mark.requires_git
def test_promote_dry_run_writes_nothing(overlay_copy: Path, tmp_path: Path) -> None:
    original = overlay_copy.read_text(encoding="utf-8")
    completed = run_release(*promote_args(tmp_path, "abc1234", extra=["--dry-run"]))
    assert completed.returncode == 0, completed.stderr + completed.stdout
    assert overlay_copy.read_text(encoding="utf-8") == original
    assert not (tmp_path / "history.jsonl").exists()


@pytest.mark.requires_git
def test_promote_pins_immutable_tag_and_digest(overlay_copy: Path, tmp_path: Path) -> None:
    tag = "a1b2c3d"
    digests = {
        "quellbrook-chat": "sha256:" + "1" * 64,
        "quellbrook-toolbox": "sha256:" + "2" * 64,
        "quellbrook-etl": "sha256:" + "3" * 64,
    }
    digest_map = tmp_path / "digests.json"
    digest_map.write_text(json.dumps(digests), encoding="utf-8")

    completed = run_release(*promote_args(tmp_path, tag, extra=["--digest-map", str(digest_map)]))
    assert completed.returncode == 0, completed.stderr + completed.stdout

    images = images_of(overlay_copy)
    assert {image["newTag"] for image in images} == {tag}
    assert {image["digest"] for image in images} == set(digests.values())
    # The overlay survives as valid YAML and keeps its comments/patches.
    assert "# Production overlay" in overlay_copy.read_text(encoding="utf-8")
    assert "kind: Kustomization" in overlay_copy.read_text(encoding="utf-8")

    records = read_history(tmp_path / "history.jsonl")
    assert len(records) == 1
    record = records[0]
    assert record["action"] == "promote"
    assert record["tag"] == tag
    assert record["previous_images"]
    assert {image["newTag"] for image in record["previous_images"]} == {BASELINE_TAG}
    assert record["evidence_path"].endswith("evidence.json")
    assert record["release_id"].startswith("rel-")

    status = run_release(
        "status",
        "--json",
        "--prod-kustomization",
        str(overlay_copy),
        "--history",
        str(tmp_path / "history.jsonl"),
        "--evidence",
        str(tmp_path / "evidence.json"),
    )
    assert status.returncode == 0, status.stderr
    payload = json.loads(status.stdout)
    assert payload["total_promotes"] == 1
    assert payload["total_rollbacks"] == 0
    assert payload["revert_rate_percent"] == 0.0
    assert payload["last_release"]["tag"] == tag
    assert {image["newTag"] for image in payload["prod_images"]} == {tag}

    history = run_release("history", "--json", "--history", str(tmp_path / "history.jsonl"))
    assert history.returncode == 0
    assert json.loads(history.stdout)[0]["action"] == "promote"


def _seed_promotion(tmp_path: Path, tag: str = "abc1234") -> dict:
    completed = run_release(*promote_args(tmp_path, tag))
    assert completed.returncode == 0, completed.stderr + completed.stdout
    return read_history(tmp_path / "history.jsonl")[-1]


@pytest.mark.requires_git
def test_rollback_restores_previous_tag_and_digest(overlay_copy: Path, tmp_path: Path) -> None:
    record = _seed_promotion(tmp_path)
    completed = run_release(
        "rollback",
        "--reason",
        "prod health regression",
        "--prod-kustomization",
        str(overlay_copy),
        "--history",
        str(tmp_path / "history.jsonl"),
        "--ledger",
        str(tmp_path / "ledger.jsonl"),
    )
    assert completed.returncode == 0, completed.stderr + completed.stdout

    images = images_of(overlay_copy)
    assert {image["newTag"] for image in images} == {BASELINE_TAG}
    assert all("digest" not in image for image in images)

    records = read_history(tmp_path / "history.jsonl")
    assert records[-1]["action"] == "rollback"
    assert records[-1]["tag"] == BASELINE_TAG
    assert records[-1]["reason"] == "prod health regression"
    assert records[-1]["rolled_back_release_id"] == record["release_id"]

    ledger_lines = [json.loads(line) for line in (tmp_path / "ledger.jsonl").read_text().splitlines() if line]
    entry = ledger_lines[-1]
    assert entry["id"].startswith("REL-ROLLBACK-")
    assert entry["session"] == "release-rollback"
    assert entry["module"] == "deploy/k8s/overlays/prod/kustomization.yaml"
    assert entry["root_cause_class"] == "release_rollback"
    assert entry["fix_type"] == "point_fix"
    assert entry["enforced_by"] == "tests/test_release.py"
    assert "prod health regression" in entry["summary"]


@pytest.mark.requires_git
def test_rollback_restores_the_previous_digest(overlay_copy: Path, tmp_path: Path) -> None:
    release = load_release_module()
    known_good = {
        "quellbrook-chat": "sha256:" + "a" * 64,
        "quellbrook-toolbox": "sha256:" + "b" * 64,
        "quellbrook-etl": "sha256:" + "c" * 64,
    }
    release.write_images(overlay_copy, {name: BASELINE_TAG for name in known_good}, known_good)
    _seed_promotion(tmp_path, tag="abc1234")
    # The promotion carried no digest map, so it clears the old digest; rollback restores both.
    completed = run_release(
        "rollback",
        "--reason",
        "restore known-good digest",
        "--prod-kustomization",
        str(overlay_copy),
        "--history",
        str(tmp_path / "history.jsonl"),
        "--ledger",
        str(tmp_path / "ledger.jsonl"),
    )
    assert completed.returncode == 0, completed.stderr + completed.stdout
    images = images_of(overlay_copy)
    assert {image["newTag"] for image in images} == {BASELINE_TAG}
    assert {image["digest"] for image in images} == set(known_good.values())


@pytest.mark.requires_git
def test_three_rollbacks_trip_the_reflect_hotspot_brake(overlay_copy: Path, tmp_path: Path) -> None:
    _seed_promotion(tmp_path)
    for index in range(3):
        completed = run_release(
            "rollback",
            "--reason",
            f"rollback {index}",
            "--prod-kustomization",
            str(overlay_copy),
            "--history",
            str(tmp_path / "history.jsonl"),
            "--ledger",
            str(tmp_path / "hotspot-ledger.jsonl"),
        )
        assert completed.returncode == 0, completed.stderr + completed.stdout

    check = subprocess.run(
        [sys.executable, str(REFLECT), "--ledger", str(tmp_path / "hotspot-ledger.jsonl"), "check", "--strict"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    assert check.returncode != 0, "three rollbacks for one module/class must trip N >= 3"
    assert "Hotspot" in check.stderr


def test_status_computes_revert_rate(overlay_copy: Path, tmp_path: Path) -> None:
    history = tmp_path / "history.jsonl"
    records = [
        {"action": "promote", "tag": "aaa1111", "release_id": "rel-p-1", "timestamp_utc": "2031-01-01T00:00:00+00:00"},
        {"action": "rollback", "tag": "0.1.0", "release_id": "rel-r-1", "timestamp_utc": "2031-01-02T00:00:00+00:00"},
        {"action": "promote", "tag": "bbb2222", "release_id": "rel-p-2", "timestamp_utc": "2031-01-03T00:00:00+00:00"},
    ]
    history.parent.mkdir(parents=True, exist_ok=True)
    history.write_text("\n".join(json.dumps(record) for record in records) + "\n", encoding="utf-8")

    completed = run_release(
        "status",
        "--json",
        "--prod-kustomization",
        str(overlay_copy),
        "--history",
        str(history),
        "--evidence",
        str(tmp_path / "missing.json"),
    )
    assert completed.returncode == 0, completed.stderr
    payload = json.loads(completed.stdout)
    assert payload["total_promotes"] == 2
    assert payload["total_rollbacks"] == 1
    assert payload["revert_rate_percent"] == 50.0
    assert payload["revert_rate_alert"] is True


def test_both_release_skills_are_byte_identical() -> None:
    """The canonical release skill is committed in harness/skills/; generated copies match it."""
    canonical = ROOT / "harness" / "skills" / "release" / "SKILL.md"
    assert canonical.is_file()
    for generated in (
        ROOT / ".claude" / "skills" / "release" / "SKILL.md",
        ROOT / ".opencode" / "skills" / "release" / "SKILL.md",
    ):
        if generated.exists():
            assert generated.read_bytes() == canonical.read_bytes(), generated
    text = canonical.read_text(encoding="utf-8")
    assert text.startswith("---\nname: release\n")
    for phrase in (
        "Immutable tag/digest pinning",
        "Mandatory preprod + Jaeger trace evidence",
        "scripts/release.py rollback",
        "feedback_ledger.jsonl",
        "revert rate",
    ):
        assert phrase in text, phrase
