"""E3-T02: offline recursive optimizer (Propose -> Probe -> Compose) with Ledger."""

from __future__ import annotations

import json
from pathlib import Path

import pytest

from hkit_data import recursion as rc
from hkit_data.evidence import Pool
from hkit_data.worktree_probe import Config, ProbeResult

K = 1
HARNESS = "version: 1\nrouting_overrides:\n  prefer_providers:\n    - local\n"


def _cfg(**overrides) -> Config:
    kw = dict(
        version=1,
        enabled=True,
        mode="parallel",
        k=K,
        editable_surface=("templates", "routing_worker_patch", "skills_agent_guidance"),
        probe_timeout_sec=60,
    )
    kw.update(overrides)
    return Config(**kw)


def _write(path: Path, text: str) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def _setup(tmp_path: Path, *, harness: str = HARNESS) -> Path:
    repo = tmp_path / "repo"
    _write(repo / "templates" / "worker_brief.md", "base worker brief\n")
    _write(repo / "harness.yaml", harness)
    return repo


def _write_parquet(path: Path, rows: list[tuple]) -> None:
    import duckdb

    path.parent.mkdir(parents=True, exist_ok=True)
    con = duckdb.connect()
    con.execute("CREATE TABLE t (record_id VARCHAR, title VARCHAR, pain_score INTEGER)")
    con.executemany("INSERT INTO t VALUES (?, ?, ?)", rows)
    con.execute(f'COPY t TO "{path.as_posix()}" (FORMAT PARQUET)')
    con.close()


def test_main_disabled_and_missing_config(tmp_path: Path, monkeypatch, capsys) -> None:
    calls: list[str] = []
    monkeypatch.setattr(rc, "run_cycle", lambda *a, **k: calls.append("cycle"))
    monkeypatch.setattr(rc.worktree_probe, "run_probe", lambda *a, **k: calls.append("probe"))

    assert rc.main(["--repo", str(tmp_path)]) == 0  # no config -> disabled
    assert json.loads(capsys.readouterr().out) == {
        "status": "disabled",
        "spent_usd": 0.0,
        "active_tokens": 0,
    }
    _write(tmp_path / ".hkit" / "harness2.yaml", "version: 1\nenabled: false\n")
    assert rc.main(["--repo", str(tmp_path)]) == 0
    assert calls == []  # never schedules proposer/probe work


def test_main_invalid_config_exit_two(tmp_path: Path, capsys) -> None:
    _write(tmp_path / ".hkit" / "harness2.yaml", "version: 2\n")
    assert rc.main(["--repo", str(tmp_path)]) == 2
    assert "hkit-harness2:" in capsys.readouterr().err


def test_select_pain_cases_integer_ranking(tmp_path: Path) -> None:
    gold = tmp_path / "signals.parquet"
    _write_parquet(gold, [("r1", "a", 5), ("r2", "b", 4), ("r3", "c", 2), ("r4", "d", 1)])
    cases = rc.select_pain_cases(gold=gold, top_n=3, min_pain_score=3)
    assert [c["case_id"] for c in cases] == ["r1", "r2"]
    assert [c["pain_score"] for c in cases] == [5.0, 4.0]
    assert [c["input"] for c in cases] == ["a", "b"]

    _write_parquet(gold, [("z", "Z", 5), ("a", "A", 5), ("m", "M", 4)])
    assert [c["case_id"] for c in rc.select_pain_cases(gold=gold, top_n=3)] == ["a", "z", "m"]

    supplied = [{"case_id": "x", "input": "i"}]
    assert rc.select_pain_cases(cases=supplied) == supplied


def test_ledger_caps_and_budgets() -> None:
    led = rc.Ledger(_cfg(k=2, max_tokens_per_cycle=100, max_usd_per_cycle=1.0), "t")
    assert (led.r_cap, led.p_cap) == (8, 6)
    assert led.can_schedule(active_tokens=100, usd=1.0)
    assert not led.can_schedule(active_tokens=101)
    assert not led.can_schedule(usd=1.1)
    led.session(label="a", active_tokens=10, usd=0.2)
    led.session(label="b", retry=True)
    assert (led.p, led.retries, led.p_cap) == (2, 1, 7)
    led.rollout(ProbeResult(verify_ok=True, active_tokens=5, cost_usd=0.1))
    assert (led.r, led.active_tokens) == (1, 15)
    assert led.budget_ok() and led.summary()["rollouts"] == 1


def test_accept_composition_gate() -> None:
    base = ProbeResult(verify_ok=True, active_tokens=100, cost_usd=0.1, compactions=1)
    better = ProbeResult(verify_ok=True, active_tokens=60, cost_usd=0.1, compactions=1)
    assert rc.accept_composition(base, better) == (True, "accept: strict improvement")
    stable = ProbeResult(verify_ok=True, active_tokens=100, cost_usd=0.1, compactions=0)
    assert rc.accept_composition(base, stable) == (True, "accept: strict improvement")
    no_loop = ProbeResult(verify_ok=True, active_tokens=100, cost_usd=0.1, loop_warned=False)
    warned = ProbeResult(verify_ok=True, active_tokens=100, cost_usd=0.1, loop_warned=True)
    assert rc.accept_composition(warned, no_loop)[0] is True

    assert rc.accept_composition(
        base, ProbeResult(verify_ok=True, active_tokens=60, tampered=True)
    ) == (
        False,
        "reject: composed worktree tampered",
    )
    assert rc.accept_composition(base, ProbeResult(verify_ok=False, active_tokens=60)) == (
        False,
        "reject: composed regressed past Degrau 0",
    )
    assert rc.accept_composition(
        ProbeResult(verify_ok=False), ProbeResult(verify_ok=False, active_tokens=60)
    ) == (False, "reject: composed failed to flip base to PASS")
    costly = ProbeResult(verify_ok=True, active_tokens=60, cost_usd=0.5)
    assert rc.accept_composition(base, costly) == (False, "reject: composed cost regression")

    tied = ProbeResult(verify_ok=True, active_tokens=100, cost_usd=0.1, compactions=1)
    assert rc.accept_composition(base, tied) == (False, rc.KEEP_BASE)
    better_free = ProbeResult(verify_ok=True, active_tokens=60, cost_usd=0.0)
    flip = rc.accept_composition(ProbeResult(verify_ok=False, active_tokens=100), better_free)
    assert flip == (True, "accept: strict improvement")

    bad_tier = {"routing_patch.yaml": "pool_models:\n  bulk_coder: frontier/slow\n"}
    ok, why = rc.accept_composition(base, better, composed_tree=bad_tier, base_harness_yaml=HARNESS)
    assert ok is False and why.startswith("reject: routing_patch.yaml:")
    good_tier = {"routing_patch.yaml": "pool_models:\n  bulk_coder: local/fast\n"}
    assert rc.accept_composition(base, better, composed_tree=good_tier, base_harness_yaml=HARNESS)[
        0
    ]


def _replay(
    tmp_path: Path,
    *,
    base: ProbeResult,
    composed: ProbeResult,
    patch: str | None = None,
    retry_bad: bool = False,
    max_tokens: int = 200000,
    max_usd: float = 5.0,
) -> tuple[dict, dict]:
    """One full Propose -> Probe -> Compose replay with injected doubles."""
    repo = _setup(tmp_path)
    cfg = _cfg(max_tokens_per_cycle=max_tokens, max_usd_per_cycle=max_usd)
    calls: dict = {"propose": [], "probe": [], "compose": 0, "retry_err": ""}

    def proposer(dim: str, context: Path, versions: Path, retry_err: str) -> str:
        calls["propose"].append(dim)
        if retry_err:
            calls["retry_err"] = retry_err
        if dim == "INV":
            _write(versions / "templates" / "templates" / "worker_brief.md", "brief optimized\n")
            bad = retry_bad and not retry_err
            text = (
                "pool_models:\n  bulk_coder: local/fast\nforbidden_key: x\n"
                if bad
                else "pool_models:\n  bulk_coder: local/fast\n"
            )
            _write(versions / "routing_worker_patch" / "routing_patch.yaml", text)
        else:
            _write(
                versions / "skills_agent_guidance" / "skills" / "orchestrate" / "SKILL.md",
                "---\ndescription: Orchestrate safely\n---\nbody\n",
            )
        return "notes for case r1"

    def probe(**kwargs) -> ProbeResult:
        calls["probe"].append(kwargs["label"])
        return base if kwargs["label"] == rc.KEEP_BASE else composed

    def composer(context: Path, versions: Path, pools) -> None:
        calls["compose"] += 1
        dest = versions / "composed"
        _write(dest / "templates" / "worker_brief.md", "brief optimized\n")
        if patch is not None:
            _write(dest / "routing_patch.yaml", patch)

    result = rc.run_cycle(
        repo,
        cfg,
        cases=[{"case_id": "r1", "input": "task"}],
        proposer_fn=proposer,
        probe_fn=probe,
        composer_fn=composer,
    )
    return result, calls


def test_full_replay_accepts_strict_improvement(tmp_path: Path) -> None:
    base = ProbeResult(verify_ok=True, active_tokens=100, cost_usd=0.1, compactions=1)
    composed = ProbeResult(verify_ok=True, active_tokens=60, cost_usd=0.1, compactions=1)
    result, calls = _replay(tmp_path, base=base, composed=composed)
    case = result["cases"][0]
    assert case["decision"] == "composed"
    assert (case["rollouts"], case["sessions"], case["retries"]) == (2, 3, 0)
    assert case["rollouts"] <= 4 * K
    assert case["sessions"] <= 3 * K + case["retries"]
    assert calls["probe"] == [rc.KEEP_BASE, "composed"]
    assert calls["compose"] == 1
    assert result["status"] == "completed" and result["spent_usd"] == pytest.approx(0.2)


def test_full_replay_retries_once_with_exact_error_prose(tmp_path: Path) -> None:
    base = ProbeResult(verify_ok=True, active_tokens=100, cost_usd=0.1)
    composed = ProbeResult(verify_ok=True, active_tokens=60, cost_usd=0.1)
    result, calls = _replay(tmp_path, base=base, composed=composed, retry_bad=True)
    case = result["cases"][0]
    assert case["retries"] == 1
    assert case["sessions"] == 4 and case["sessions"] <= 3 * K + case["retries"]
    assert calls["propose"] == ["INV", "INV", "DOM"]
    assert "forbidden top-level key" in calls["retry_err"]
    assert case["decision"] == "composed"


def test_full_replay_rejections(tmp_path: Path) -> None:
    base = ProbeResult(verify_ok=True, active_tokens=100, cost_usd=0.1, compactions=1)
    tied = ProbeResult(verify_ok=True, active_tokens=100, cost_usd=0.1, compactions=1)
    costly = ProbeResult(verify_ok=True, active_tokens=60, cost_usd=0.5)
    better = ProbeResult(verify_ok=True, active_tokens=60, cost_usd=0.1)
    tampered = ProbeResult(verify_ok=True, active_tokens=60, tampered=True)
    for index, (composed, patch) in enumerate(
        [
            (tied, None),
            (costly, None),
            (better, "pool_models:\n  bulk_coder: frontier/slow\n"),
            (tampered, None),
        ]
    ):
        result, _ = _replay(tmp_path / f"c{index}", base=base, composed=composed, patch=patch)
        assert result["cases"][0]["decision"] == rc.KEEP_BASE


def test_full_replay_aborts_on_token_budget(tmp_path: Path) -> None:
    base = ProbeResult(verify_ok=True, active_tokens=100, cost_usd=0.1)
    composed = ProbeResult(verify_ok=True, active_tokens=60, cost_usd=0.1)
    result, calls = _replay(tmp_path, base=base, composed=composed, max_tokens=50)
    assert result["status"] == "error" and result["aborted"]
    assert result["cases"][0]["aborted"]
    assert calls["probe"] == [rc.KEEP_BASE]  # composition never probed


PROJECT_SKILL = "---\ndescription: Optimized project skill\n---\nbody\n"


def test_default_composer_writes_all_nonempty_pools(tmp_path: Path) -> None:
    pools = [
        Pool(
            label="templates",
            surface=rc.SurfaceSpec.TEMPLATES,
            tree={"templates/worker_brief.md": "brief\n"},
        ),
        Pool(
            label="project_skills",
            surface=rc.SurfaceSpec.PROJECT_SKILLS,
            tree={".hkit/skills/my-skill/SKILL.md": PROJECT_SKILL},
        ),
        Pool(label="empty", surface=rc.SurfaceSpec.VERIFY_RULES_PROPOSED, tree={}),
    ]
    rc._default_composer(tmp_path / "context", tmp_path / "versions", pools)
    composed = tmp_path / "versions" / "composed"
    assert (composed / "templates" / "worker_brief.md").read_text() == "brief\n"
    assert (composed / ".hkit" / "skills" / "my-skill" / "SKILL.md").read_text() == PROJECT_SKILL
    assert not (composed / "proposed_verify_rules.yaml").exists()


def test_provenance_and_project_skills_roundtrip(tmp_path: Path) -> None:
    base = ProbeResult(verify_ok=True, active_tokens=100, cost_usd=0.1, compactions=1)
    composed = ProbeResult(
        verify_ok=True,
        active_tokens=60,
        cost_usd=0.1,
        compactions=1,
        receipt_hash="rcpt-1",
        run_id="run-1",
    )
    repo = _setup(tmp_path)
    cfg = _cfg(editable_surface=("project_skills",))
    seen_dims: list[str] = []

    def proposer(dim: str, context: Path, versions: Path, retry_err: str) -> str:
        seen_dims.append(dim)
        _write(
            versions / "project_skills" / ".hkit" / "skills" / "my-skill" / "SKILL.md",
            PROJECT_SKILL,
        )
        return "notes for case r1"

    def probe(**kwargs) -> ProbeResult:
        return base if kwargs["label"] == rc.KEEP_BASE else composed

    result = rc.run_cycle(
        repo,
        cfg,
        cases=[{"case_id": "r1", "input": "task"}],
        proposer_fn=proposer,
        probe_fn=probe,
    )
    assert seen_dims == ["INV", "DOM"]  # only DOM has an editable surface here
    assert rc.SurfaceSpec.PROJECT_SKILLS in rc.DOM_SURFACES
    case = result["cases"][0]
    assert case["decision"] == "composed"
    assert case["receipt_hash"] == "rcpt-1"
    assert case["run_id"] == "run-1"
    assert case["surface_tree"] == {".hkit/skills/my-skill/SKILL.md": PROJECT_SKILL}
    for key in ("receipt_hash", "run_id", "surface_tree"):
        assert result[key] == case[key]
    candidate = repo / ".storage" / "harness" / "cycles" / "cycle" / "r1" / "composed-candidate"
    assert (candidate / ".hkit" / "skills" / "my-skill" / "SKILL.md").read_text() == PROJECT_SKILL
