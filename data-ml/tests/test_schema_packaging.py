"""SPEC-H24 AC-6: schemas ship in the hkit-data wheel and resolve outside a checkout."""

from __future__ import annotations

import subprocess
import zipfile
from pathlib import Path

import pytest

from hkit_data import medallion, verify_common

_DATA_ML_ROOT = Path(__file__).resolve().parents[1]
_REPO_ROOT = _DATA_ML_ROOT.parent


# SPEC-H24:AC-6
# SPEC-H66:AC-2 — schema recipe: wheel packaging keeps every schema resolvable.
def test_wheel_contains_every_schema(tmp_path: Path) -> None:
    result = subprocess.run(
        ["uv", "build", "--wheel", "-o", str(tmp_path)],
        cwd=_DATA_ML_ROOT,
        capture_output=True,
        text=True,
        check=False,
        timeout=300,
    )
    assert result.returncode == 0, result.stderr
    wheels = list(tmp_path.glob("*.whl"))
    assert len(wheels) == 1
    with zipfile.ZipFile(wheels[0]) as wheel:
        names = set(wheel.namelist())
    expected = {
        f"hkit_data/_schemas/{path.name}"
        for path in (_REPO_ROOT / "schemas").iterdir()
        if path.is_file()
    }
    assert "hkit_data/_schemas/gold_projections.schema.json" in names
    assert expected <= names, expected - names


# SPEC-H24:AC-6
def test_schema_dir_prefers_checkout_without_override(monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.delenv("HKIT_SCHEMA_DIR", raising=False)
    assert verify_common.schema_dir() == _REPO_ROOT / "schemas"


# SPEC-H24:AC-6
def test_default_schema_dir_falls_back_to_packaged_copy(tmp_path: Path) -> None:
    module = tmp_path / "a" / "b" / "c" / "hkit_data" / "medallion.py"
    module.parent.mkdir(parents=True)
    assert medallion.default_schema_dir(module) == module.parent / "_schemas"
