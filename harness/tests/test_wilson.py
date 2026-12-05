"""Wilson score interval tests for harness.ab_test."""

from __future__ import annotations

import sys
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT))

from harness.ab_test import wilson_interval


class TestWilsonInterval:
    """Tests for the Wilson score interval helper."""

    def test_basic_case(self) -> None:
        """wilson_interval(3, 5) == (0.2307, 0.8824)."""
        result = wilson_interval(3, 5)
        assert result == (0.2307, 0.8824)

    def test_zero_trials(self) -> None:
        """n == 0 returns (0.0, 1.0)."""
        result = wilson_interval(0, 0)
        assert result == (0.0, 1.0)

    def test_all_successes(self) -> None:
        """All successes: wilson_interval(10, 10)."""
        result = wilson_interval(10, 10)
        assert result == (0.7225, 1.0)

    def test_no_successes(self) -> None:
        """No successes: wilson_interval(0, 10)."""
        result = wilson_interval(0, 10)
        assert result == (0.0, 0.2775)

    def test_negative_n(self) -> None:
        """n < 0 raises ValueError."""
        with pytest.raises(ValueError):
            wilson_interval(0, -1)

    def test_negative_successes(self) -> None:
        """successes < 0 raises ValueError."""
        with pytest.raises(ValueError):
            wilson_interval(-1, 10)

    def test_successes_exceeds_n(self) -> None:
        """successes > n raises ValueError."""
        with pytest.raises(ValueError):
            wilson_interval(15, 10)

    def test_z_negative(self) -> None:
        """z <= 0 raises ValueError."""
        with pytest.raises(ValueError):
            wilson_interval(3, 5, z=-1.96)

    def test_z_zero(self) -> None:
        """z == 0 raises ValueError."""
        with pytest.raises(ValueError):
            wilson_interval(3, 5, z=0.0)

    def test_clamping(self) -> None:
        """Results are clamped to [0.0, 1.0]."""
        result = wilson_interval(0, 1)
        assert result[0] >= 0.0 and result[1] <= 1.0

    def test_rounding(self) -> None:
        """Results are rounded to 4 decimal places."""
        result = wilson_interval(1, 3)
        # Check all values have exactly 4 decimal places
        lower, upper = result
        assert lower == round(lower, 4)
        assert upper == round(upper, 4)
