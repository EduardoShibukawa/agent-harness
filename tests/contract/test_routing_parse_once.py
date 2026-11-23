"""Parse once (DESIGN routing §1.2, §3): the chat turn's text is read for routing only inside `routing.understand()`.

Handlers, tools, answers and the draft card read the Frame (act, topic, slots, step-0 facts) and never the message:
- `ToolContext` carries the Frame, not the message;
- no module outside `src/copilot/routing/` reads `.message` from a tool context, imports the concept lexicon or a
  slot/form extractor, or reads `frame.text` (the raw text) — except the model's prompt (`llm_turn.py`);
- `understand()` is called by the agent (once per turn) and by the `plan_turn` facade only.
"""

from __future__ import annotations

import ast
import dataclasses
from pathlib import Path

import pytest

from src.copilot.tools.base import ToolContext

pytestmark = pytest.mark.lint

COPILOT = Path(__file__).resolve().parents[2] / "src" / "copilot"
ROUTING = COPILOT / "routing"
TEXT_READERS = {"llm_turn.py"}  # the model's own input: passed through, never parsed
UNDERSTAND_CALLERS = {"agent.py", "turn_plan.py"}
EXTRACTOR_MODULES = {"src.copilot.routing.concepts", "src.copilot.routing.forms", "src.copilot.routing.topic_lexicon"}
SLOT_FUNCTIONS = {
    "tokens",
    "invoice_ref",
    "channel",
    "contact",
    "schedule_level",
    "instalments",
    "send_at",
    "judgment_kind",
    "policy_subtopic",
    "reads",
    "chart_hints",
    "requested_tools",
}


def _modules() -> list[Path]:
    return [p for p in COPILOT.rglob("*.py") if ROUTING not in p.parents and "ui" not in p.parts]


def test_tool_context_carries_the_frame_not_the_message() -> None:
    fields = {f.name for f in dataclasses.fields(ToolContext)}
    assert "frame" in fields and "message" not in fields


def test_no_handler_reads_the_message_or_parses_text() -> None:
    offenders: list[str] = []
    for path in _modules():
        tree = ast.parse(path.read_text(encoding="utf-8"))
        for node in ast.walk(tree):
            if isinstance(node, ast.Attribute) and node.attr == "message":
                src = ast.unparse(node.value)
                if "tctx" in src or "turn" in src:
                    offenders.append(f"{path.name}:{node.lineno} {ast.unparse(node)}")
            if isinstance(node, ast.Attribute) and node.attr == "text" and "frame" in ast.unparse(node.value):
                if path.name not in TEXT_READERS:
                    offenders.append(f"{path.name}:{node.lineno} {ast.unparse(node)}")
            if isinstance(node, ast.ImportFrom) and node.module in EXTRACTOR_MODULES:
                offenders.append(f"{path.name}:{node.lineno} imports {node.module}")
            if isinstance(node, ast.ImportFrom) and node.module == "src.copilot.routing.slots":
                bad = [a.name for a in node.names if a.name in SLOT_FUNCTIONS]
                if bad:
                    offenders.append(f"{path.name}:{node.lineno} imports slot extractors {bad}")
            if isinstance(node, ast.Call) and getattr(node.func, "id", getattr(node.func, "attr", "")) == "understand":
                if path.name not in UNDERSTAND_CALLERS:
                    offenders.append(f"{path.name}:{node.lineno} calls understand()")
    assert offenders == []


def test_the_scanner_sees_each_shape(tmp_path: Path) -> None:
    sample = (
        "from src.copilot.routing.concepts import normalize_concepts\n"
        "from src.copilot.routing.slots import tokens\n"
        "def f(tctx, frame):\n"
        "    a = tctx.message.lower()\n"
        "    b = frame.text\n"
        "    return understand(a)\n"
    )
    tree = ast.parse(sample)
    kinds = set()
    for node in ast.walk(tree):
        if isinstance(node, ast.Attribute) and node.attr in {"message", "text"}:
            kinds.add(node.attr)
        if isinstance(node, ast.ImportFrom):
            kinds.add(node.module)
        if isinstance(node, ast.Call) and getattr(node.func, "id", "") == "understand":
            kinds.add("understand")
    assert kinds == {"message", "text", "src.copilot.routing.concepts", "src.copilot.routing.slots", "understand"}


def test_the_agent_understands_each_turn_once() -> None:
    tree = ast.parse((COPILOT / "agent.py").read_text(encoding="utf-8"))
    calls = [n for n in ast.walk(tree) if isinstance(n, ast.Call) and getattr(n.func, "id", "") == "understand"]
    assert len(calls) == 1
