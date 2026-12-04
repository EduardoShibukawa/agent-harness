"""M10 — post-compaction repeat-read analysis tests."""

from __future__ import annotations

from hkit_data.repeats import analyze_repeats


def _read(path, offset=None, limit=None):
    inp = {"file_path": path}
    if offset is not None:
        inp["offset"] = offset
    if limit is not None:
        inp["limit"] = limit
    return {"type": "assistant", "content": [{"type": "tool_use", "name": "Read", "input": inp}]}


def _compact():
    return {"type": "compaction"}


def test_no_reads():
    r = analyze_repeats([])
    assert r["total_reads"] == 0
    assert r["repeats"] == 0
    assert r["compactions"] == 0
    assert r["post_compaction_reads"] == 0


def test_simple_repeat():
    t = [_read("a.py"), _read("a.py")]
    r = analyze_repeats(t)
    assert r["total_reads"] == 2
    assert r["unique_files"] == 1
    assert r["repeats"] == 1
    assert r["range_matches"] == 1


def test_compaction_counts():
    t = [_read("a.py"), _compact(), _read("a.py")]
    r = analyze_repeats(t)
    assert r["compactions"] == 1
    assert r["post_compaction_reads"] == 1
    assert r["post_compaction_repeats"] == 1


def test_range_mismatch():
    t = [_read("a.py", offset=1, limit=10), _read("a.py", offset=5, limit=5)]
    r = analyze_repeats(t)
    assert r["range_matches"] == 0


def test_multiple_files():
    t = [_read("a.py"), _read("b.py"), _read("a.py")]
    r = analyze_repeats(t)
    assert r["total_reads"] == 3
    assert r["unique_files"] == 2
    assert r["repeats"] == 1


def test_openai_shape():
    t = [
        {"role": "compaction"},
        {"tool": "read", "input": {"path": "x.rs", "offset": 1, "limit": 5}},
    ]
    r = analyze_repeats(t)
    assert r["total_reads"] == 1
    assert r["post_compaction_reads"] == 1
