"""SPEC-H79: specs and tasks live under each app, a task is required, the roadmap links there."""

from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
APPS = ("agent", "orchestrator", "workshop", "hkit", "data-ml")


# SPEC-H79:AC-1
def test_each_app_has_specs_and_tasks_folders() -> None:
    for app in APPS:
        for kind in ("specs", "tasks"):
            folder = ROOT / "docs" / "apps" / app / kind
            assert folder.is_dir() and any(folder.iterdir()), f"missing or empty: {folder.relative_to(ROOT)}"


# SPEC-H79:AC-2
def test_worker_template_and_worker_done_require_a_task() -> None:
    brief = (ROOT / "templates" / "worker_brief.md").read_text(encoding="utf-8")
    assert "`app` and `task` are required fields" in brief
    assert "worker_done --task-id <task_id>" in brief
    assert "(`--task-id` is required.)" in brief


# SPEC-H79:AC-3
def test_roadmap_links_to_the_app_folders() -> None:
    roadmap = (ROOT / "VISION_AND_MVP.md").read_text(encoding="utf-8")
    for app in APPS:
        for kind in ("specs", "tasks"):
            assert f"](docs/apps/{app}/{kind}/)" in roadmap, f"no roadmap link to {app} {kind}"
