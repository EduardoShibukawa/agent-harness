"""Hidden verifier for task_06: AGENTS.md line count."""
from pathlib import Path

def test_agents_md_lines():
    root = Path(__file__).resolve().parents[3]
    lines = (root / "AGENTS.md").read_text().splitlines()
    assert len(lines) <= 80, f"AGENTS.md has {len(lines)} lines (>80)"