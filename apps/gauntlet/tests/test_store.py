from gauntlet.store import ARTIFACTS, RunStore, list_runs, new_run_id, read_json


def test_run_id_is_stable():
    store = RunStore("/tmp/runs", "fixed-id")
    assert store.run_id == "fixed-id"
    assert store.path.name == "fixed-id"
    assert new_run_id()


def test_writes_all_artifacts_atomically(tmp_path):
    store = RunStore(tmp_path, "r1")
    store.write_task("tarefa")
    store.write_changes("patch")
    store.write_verify({"passed": True, "checks": []})
    store.write_decision({"outcome": "PASS", "reason_code": "CHECKS_GREEN"})
    store.write_summary("# Summary")
    store.write_plan({"schema_version": 1, "status": "OK", "proposals": [], "synthesis": "s"})
    store.write_self_eval(
        {"schema_version": 1, "run_id": "r1", "round": 1, "score": 100, "risk_signals": []}
    )
    store.write_approval({"schema_version": 1, "run_id": "r1", "requires_human_approval": True})
    store.write_lanes({"schema_version": 1, "lanes": [], "execution": "sequential"})
    store.write_cost({"schema_version": 1, "origin": "injected", "spent_usd": 0.0})
    assert sorted(p.name for p in store.path.iterdir()) == sorted(ARTIFACTS)
    assert read_json(store.path / "verify.json")["passed"] is True


def test_write_verify_redacts(tmp_path):
    store = RunStore(tmp_path, "r1")
    secret = "sk-" + "abcdefgh1234"
    store.write_verify({"excerpt": secret})
    raw = (store.path / "verify.json").read_text()
    assert secret not in raw


def test_atomic_write_leaves_no_temp_files(tmp_path):
    store = RunStore(tmp_path, "r1")
    store.write_task("t" * 100)
    assert not list(store.path.glob("*.tmp"))


def test_list_runs_and_filter(tmp_path):
    for rid, outcome in (("r1", "PASS"), ("r2", "STOP")):
        store = RunStore(tmp_path, rid)
        store.write_decision({"outcome": outcome, "reason_code": "X", "round": 1})
    runs = list_runs(tmp_path)
    assert [r["run_id"] for r in runs] == ["r1", "r2"]
    assert list_runs(tmp_path, "r1")[0]["outcome"] == "PASS"


def test_write_review_round_history_keeps_latest(tmp_path):
    store = RunStore(tmp_path, "r1")
    store.write_review("security", {"reviewer": "security", "verdict": "CONCERN"}, round_number=1)
    store.write_review("security", {"reviewer": "security", "verdict": "CLEAN"}, round_number=2)

    latest = read_json(store.path / "reviews" / "security.json")
    r1 = read_json(store.path / "reviews" / "round-1" / "security.json")
    r2 = read_json(store.path / "reviews" / "round-2" / "security.json")
    assert latest["verdict"] == "CLEAN"
    assert r1["verdict"] == "CONCERN"
    assert r2["verdict"] == "CLEAN"


def test_read_rounds_returns_per_round_snapshots(tmp_path):
    store = RunStore(tmp_path, "r1")
    store.write_verify({"passed": False, "checks": [], "round": 1}, round_number=1)
    store.write_decision(
        {"outcome": "FIX", "reason_code": "CHECKS_FAILED", "round": 1}, round_number=1
    )
    store.write_review("security", {"reviewer": "security", "verdict": "CONCERN"}, round_number=1)
    store.write_verify({"passed": True, "checks": [], "round": 2}, round_number=2)
    store.write_decision(
        {"outcome": "PASS", "reason_code": "CHECKS_GREEN", "round": 2}, round_number=2
    )
    store.write_review("security", {"reviewer": "security", "verdict": "CLEAN"}, round_number=2)

    from gauntlet.store import read_rounds

    rounds = read_rounds(store.path)
    assert [r["round"] for r in rounds] == [1, 2]
    assert rounds[0]["decision"]["outcome"] == "FIX"
    assert rounds[0]["reviews"]["security"]["verdict"] == "CONCERN"
    assert rounds[1]["decision"]["outcome"] == "PASS"
    assert rounds[1]["reviews"]["security"]["verdict"] == "CLEAN"


def test_write_changes_per_round_and_read_round_patch(tmp_path):
    store = RunStore(tmp_path, "r1")
    p1 = "--- a/a.py\n+++ b/a.py\n@@\n-old\n+new\n"
    p2 = "--- a/b.py\n+++ b/b.py\n@@\n-x\n+y\n+z\n"
    store.write_changes(p1, round_number=1)
    store.write_changes(p2, round_number=2)

    # latest is last
    assert (store.path / "changes.patch").read_text(encoding="utf-8") == p2
    assert (store.path / "rounds" / "round-1" / "changes.patch").read_text(encoding="utf-8") == p1
    assert (store.path / "rounds" / "round-2" / "changes.patch").read_text(encoding="utf-8") == p2

    from gauntlet.store import read_round

    r1 = read_round(store.path, 1)
    assert r1["patch"] == p1
    assert r1["patch_summary"]["files"] == ["a.py"]
    assert r1["patch_summary"]["added"] == 1
    assert r1["patch_summary"]["removed"] == 1
    assert r1["patch_artifact"] == "rounds/round-1/changes.patch"
