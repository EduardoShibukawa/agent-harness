"""D10: the gold shared by the tests is read-only, so no test can corrupt it for the others."""

from __future__ import annotations

import os
from pathlib import Path

import pytest

from tests.conftest import copy_shared_gold

pytestmark = pytest.mark.skipif(hasattr(os, "geteuid") and os.geteuid() == 0, reason="root ignores file modes")


def test_writing_the_shared_gold_fails_directly_and_through_a_linked_storage(
    shared_gold_storage: Path, fresh_storage: Path
) -> None:
    for gold in (shared_gold_storage / "medallion" / "gold", fresh_storage / "medallion" / "gold"):
        target = gold / "customer_360.parquet"
        before = target.read_bytes()
        with pytest.raises(PermissionError):
            target.write_bytes(b"corrupt")
        with pytest.raises(PermissionError):
            (gold / "new.parquet").write_bytes(b"x")
        with pytest.raises(PermissionError):
            target.unlink()
        assert target.read_bytes() == before


def test_a_copy_is_private_and_writable(tmp_path: Path, shared_gold_storage: Path) -> None:
    copy = copy_shared_gold(tmp_path / "medallion")
    (copy / "gold" / "customer_360.parquet").write_bytes(b"mine")
    assert (shared_gold_storage / "medallion" / "gold" / "customer_360.parquet").read_bytes() != b"mine"
