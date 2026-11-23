"""GOV-003 §6.4 / round 11b: AST / source-text checks for the concept lexicon and decision table.

These are lint invariants (run by ``make lint``): deciding modules compile no regex and do no
substring routing, the lexicon and decision table are total, and the scanner recognises each
substring shape. The live EN/PT metamorphic checks live in ``tests/unit/test_routing_parity.py``.
"""

from __future__ import annotations

import ast
import tempfile
from pathlib import Path

import pytest

from src.copilot.routing import understand
from src.copilot.routing.concepts import PHRASE_CONCEPTS, WORD_CONCEPTS
from src.copilot.routing.table import DECISION_TABLE
from src.copilot.turn_plan import PLAN_MODES, TurnPlan

pytestmark = pytest.mark.lint

COPILOT = Path(__file__).resolve().parents[2] / "src" / "copilot"
DECIDERS = ("turn_plan", "next_best_action", "intent", "policy_answers", "deterministic", "routing/table")


def test_the_deciding_modules_compile_no_pattern_of_their_own() -> None:
    for module in DECIDERS:
        tree = ast.parse((COPILOT / f"{module}.py").read_text(encoding="utf-8"))
        compiles = [
            node.lineno
            for node in ast.walk(tree)
            if isinstance(node, ast.Call)
            and isinstance(node.func, ast.Attribute)
            and node.func.attr == "compile"
            and getattr(node.func.value, "id", "") == "re"
        ]
        assert compiles == [], (module, compiles)


def _substring_routing(module: str) -> list[str]:
    """`"word" in text`, `any(kw in text for kw in (...))`, `text.startswith(...)`, literal regex calls."""
    tree = ast.parse((COPILOT / f"{module}.py").read_text(encoding="utf-8"))
    found = []
    for node in ast.walk(tree):
        if isinstance(node, (ast.GeneratorExp, ast.ListComp, ast.SetComp)):
            for gen in node.generators:
                literal = isinstance(gen.iter, (ast.Tuple, ast.List, ast.Set)) and all(
                    isinstance(e, ast.Constant) and isinstance(e.value, str) for e in gen.iter.elts
                )
                if literal and isinstance(gen.target, ast.Name):
                    for sub in ast.walk(node.elt):
                        uses_target = any(isinstance(n, ast.Name) and n.id == gen.target.id for n in ast.walk(sub))
                        if uses_target and (
                            isinstance(sub, ast.Compare)
                            and any(isinstance(o, (ast.In, ast.NotIn)) for o in sub.ops)
                            or isinstance(sub, ast.Call)
                            and getattr(sub.func, "attr", "") in {"startswith", "endswith"}
                        ):
                            found.append(f"{module}.py:{node.lineno} any(<literal> in text)")
        if (
            isinstance(node, ast.Compare)
            and any(isinstance(o, (ast.In, ast.NotIn)) for o in node.ops)
            and isinstance(node.left, ast.Constant)
            and isinstance(node.left.value, str)
        ):
            # Allow checking against normalized concept tags (e.g. "MECH:CALL" in c), disallow raw word checks in DECIDERS
            if not (
                ":" in node.left.value
                or node.left.value
                in {
                    "mark_paid",
                    "prompt_injection",
                    "cross_customer",
                    "open_ended",
                    "policy",
                    "settlements",
                    "why_unpaid",
                    "channel",
                    "next_step",
                    "concern",
                    "sms",
                    "propose_payment_plan",
                    "offer_autopay",
                    "set_reminder_schedule",
                    "place_outbound_call",
                    "schedule_message",
                }
            ):
                found.append(f"{module}.py:{node.lineno} {node.left.value!r} in text")
        if isinstance(node, ast.Call) and isinstance(node.func, ast.Attribute):
            literal_arg = bool(node.args) and isinstance(node.args[0], (ast.Constant, ast.JoinedStr, ast.Tuple))
            if getattr(node.func.value, "id", "") == "re" and literal_arg:
                found.append(f"{module}.py:{node.lineno} re.{node.func.attr}(literal)")
            elif node.func.attr in {"startswith", "endswith"} and literal_arg:
                found.append(f"{module}.py:{node.lineno} .{node.func.attr}(literal)")
    return found


def test_no_substring_decides_a_route() -> None:
    """ARCH-41 + GOV-003 §6.4: deciders use Frame & whole-word concept dictionaries, not substring tuples."""
    offenders = [hit for module in DECIDERS for hit in _substring_routing(module)]
    assert offenders == []


def test_the_scanner_finds_each_substring_shape() -> None:
    sample = (
        "import re\n"
        "def f(m):\n"
        "    a = 'firm' in m\n"
        "    b = any(kw in m for kw in ('gentle', 'firm'))\n"
        "    c = m.startswith(('how do ',))\n"
        "    d = re.search(r'\\bfirm\\b', m)\n"
        "    e = any(m.startswith(p) for p in ('how ',))\n"
    )
    with tempfile.TemporaryDirectory() as tmp:
        global COPILOT
        saved, COPILOT = COPILOT, Path(tmp)
        try:
            (Path(tmp) / "sample.py").write_text(sample)
            kinds = {hit.split(" ", 1)[1] for hit in _substring_routing("sample")}
        finally:
            COPILOT = saved
    assert kinds == {"'firm' in text", "any(<literal> in text)", ".startswith(literal)", "re.search(literal)"}


def test_lexicon_and_decision_table_are_total_and_non_cascade() -> None:
    assert len(PHRASE_CONCEPTS) >= 80 and len(WORD_CONCEPTS) >= 120
    # Legacy 59-regex SIGNALS table has been replaced by the Frame + concept lexicon.
    assert not hasattr(__import__("src.copilot.routing.concepts", fromlist=["*"]), "SIGNALS")
    # Every PLAN_MODE is represented in DECISION_TABLE (the model's own turn comes from the read row).
    table_modes = {row.mode for row, _ in DECISION_TABLE} | {"llm"}
    assert table_modes == PLAN_MODES
    # Structural invariant (adapted from GOV-003 §6.4 TurnFrame): act == 'question' never drafts in Frame or TurnPlan.
    from dataclasses import replace

    with pytest.raises(ValueError, match="Frame invariant violated"):
        replace(understand("What does a call cost?"), act="question", mode="draft")
    with pytest.raises(AssertionError, match="only a draft plan"):
        TurnPlan(
            mode="policy",
            read_tools=(),
            write_tools_allowed=frozenset({"send_payment_link_reminder"}),
            requires_llm=False,
            language="en",
            reason="x",
        )
    with pytest.raises(AssertionError, match="question frame never drafts"):
        TurnPlan(
            mode="draft",
            read_tools=(),
            write_tools_allowed=frozenset({"place_outbound_call"}),
            requires_llm=False,
            language="en",
            reason="x",
            frame=understand("What does a call cost?"),
        )
