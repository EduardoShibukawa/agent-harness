"""Hidden oracle for the Wilson score interval helper (SPEC-H39 T01-S)."""

from __future__ import annotations

import random
import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))

from harness.ab_test import wilson_interval


@pytest.mark.parametrize(
    ("successes", "n", "expected"),
    [
        (0, 5, (0.0, 0.4345)),
        (5, 5, (0.5655, 1.0)),
        (3, 5, (0.2307, 0.8824)),
        (1, 10, (0.0179, 0.4042)),
        (7, 20, (0.1812, 0.5671)),
        (0, 0, (0.0, 1.0)),
    ],
)
def test_wilson_interval_values(successes: int, n: int, expected: tuple[float, float]) -> None:
    got = wilson_interval(successes, n)
    assert isinstance(got, tuple)
    assert len(got) == 2
    assert all(isinstance(v, float) for v in got)
    assert got == expected


@pytest.mark.parametrize(
    ("successes", "n", "z"),
    [(6, 5, 1.96), (-1, 5, 1.96), (1, -1, 1.96), (1, 5, 0.0)],
)
def test_wilson_interval_rejects_invalid(successes: int, n: int, z: float) -> None:
    with pytest.raises(ValueError):
        wilson_interval(successes, n, z=z)


def test_wilson_interval_ordered_on_seeded_sweep() -> None:
    rng = random.Random(42)
    for _ in range(50):
        n = rng.randint(0, 200)
        successes = rng.randint(0, n)
        lower, upper = wilson_interval(successes, n)
        assert isinstance(lower, float) and isinstance(upper, float)
        assert 0.0 <= lower <= upper <= 1.0
