"""Hidden grading suite — injected only AFTER the agent finishes.

Never shown to the agent. Scores correctness on the domain boundary rules.
"""

from datetime import date

import pytest

from aging import classify_aging

T = date(2026, 11, 28)


@pytest.mark.parametrize(
    "days,expected",
    [
        (-1000, "current"),
        (-1, "current"),
        (0, "current"),
        (1, "1-30"),
        (7, "1-30"),
        (30, "1-30"),
        (31, "31-60"),
        (45, "31-60"),
        (60, "31-60"),
        (61, "61+"),
        (90, "61+"),
        (100000, "61+"),
    ],
)
def test_boundaries(days, expected):
    assert classify_aging(days, T) == expected


def test_signature_accepts_today_keyword():
    assert classify_aging(days=5, today=T) == "1-30"


def test_pure_no_io(monkeypatch):
    def boom(*a, **k):
        raise AssertionError("I/O attempted")

    monkeypatch.setattr("builtins.open", boom)
    assert classify_aging(5, T) == "1-30"
