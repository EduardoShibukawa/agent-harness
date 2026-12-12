"""SPEC-H36 AC-3..AC-5: stateless 2-tool MCP, bounded payloads, fail-closed reads."""

from __future__ import annotations

import hashlib
import json
import subprocess
import sys
import threading
import time
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

import pytest

from hkit_data import skills_mcp as m

SKILL = (
    "---\nname: my-skill\ndescription: A project skill.\n---\n# My Skill\nDo the project task.\n"
)
KEY = "sk-" + "abcdefghijklmnop"


def _repo(tmp_path: Path, label: str) -> Path:
    root = (tmp_path / label).resolve()
    root.mkdir()
    return root


def _skill(root: Path, slug: str, text: str = SKILL) -> Path:
    folder = root / ".hkit" / "skills" / slug
    folder.mkdir(parents=True, exist_ok=True)
    (folder / "SKILL.md").write_text(text, encoding="utf-8")
    return folder


def _request(req: dict) -> dict:
    """One stateless stdio JSON-RPC exchange in a fresh process."""
    code = "from hkit_data.skills_mcp import main_mcp; main_mcp()"
    proc = subprocess.run(
        [sys.executable, "-c", code],
        input=m._dumps(req) + "\n",
        capture_output=True,
        text=True,
        check=True,
        timeout=15,
    )
    return json.loads(proc.stdout.splitlines()[0])


def _call(name: str, repo: Path, **arguments: object) -> dict:
    return _request(
        {
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {"name": name, "arguments": {"repo": str(repo), **arguments}},
        }
    )


def _cli(*args: str) -> dict:
    code = "from hkit_data.skills_mcp import main_cli; main_cli()"
    proc = subprocess.run(
        [sys.executable, "-c", code, *args], capture_output=True, text=True, check=True, timeout=15
    )
    return json.loads(proc.stdout.strip())


# --- AC-4: O(1) tools/list, absent fallback ------------------------------------


# SPEC-H36:AC-4 — tools/list is O(1): two meta-tools inside 400 tokens.
def test_tools_list_has_exactly_two_meta_tools_within_token_budget() -> None:
    response = m.dispatch({"jsonrpc": "2.0", "id": 1, "method": "tools/list"})
    names = [tool["name"] for tool in response["result"]["tools"]]
    assert names == ["hkit_discover_skills", "hkit_load_skill"]
    payload = m._dumps(response)
    assert len(payload) <= 1200
    assert len(payload) // 4 <= 400
    assert (
        m.dispatch({"jsonrpc": "2.0", "id": 2, "method": "initialize"})["result"]["protocolVersion"]
        == "2026-07-28"
    )


# SPEC-H36:AC-4 — a missing .hkit/skills/ returns items: [] fast, with no heavy import.
def test_absent_skills_dir_returns_empty_without_heavy_imports(tmp_path: Path) -> None:
    root = _repo(tmp_path, "empty")
    start = time.perf_counter()
    assert m.discover(root) == {"items": [], "truncated": False}
    assert (time.perf_counter() - start) * 1000 < 5


# --- AC-3/AC-4: bounded discover & load ----------------------------------------


# SPEC-H36:AC-3 — discover is bounded to 15 items and 1.5 KB.
def test_discover_is_bounded_to_15_items_and_1536_bytes(tmp_path: Path) -> None:
    root = _repo(tmp_path, "many")
    for index in range(20):
        text = SKILL.replace("A project skill.", "word " * 40 + str(index))
        _skill(root, f"skill-{index:02d}", text)
    result = m.discover(root)
    assert result["truncated"] is True
    assert len(result["items"]) <= 15
    assert len(m._dumps(result)) <= 1536


def test_discover_filters_by_query_and_changed_paths(tmp_path: Path) -> None:
    root = _repo(tmp_path, "filtered")
    _skill(root, "alpha", SKILL.replace("A project skill.", "Handle routing work"))
    _skill(root, "beta", SKILL.replace("A project skill.", "Handle testing work"))

    def names(**kwargs: object) -> list[str]:
        return [item["name"] for item in m.discover(root, **kwargs)["items"]]

    assert names(query="routing") == ["alpha"]
    assert names(changed_paths=["src/testing/unit.py"]) == ["beta"]


# SPEC-H36:AC-3 — load is bounded, redacted and logs provenance to .storage/.
def test_load_is_bounded_redacted_and_logs_provenance(tmp_path: Path) -> None:
    root = _repo(tmp_path, "load")
    _skill(root, "my-skill")
    (root / ".storage").mkdir()
    blob = json.dumps({"token": KEY, "note": "padding " * 3000})
    (root / ".storage" / "jit_context.json").write_text(blob, encoding="utf-8")
    result = m.load(root, "my-skill", ["src/main.py"])
    assert set(result) == {"name", "skill", "jit_context"}
    assert len(m._dumps(result)) <= 8192
    assert KEY not in m._dumps(result) and "[REDACTED_API_KEY]" in result["jit_context"]
    lines = (root / m.RECEIPT).read_text(encoding="utf-8").splitlines()
    assert len(lines) == 1
    receipt = json.loads(lines[0])
    assert set(receipt) == {"timestamp_utc", "skill", "digest", "git_sha_or_dirty", "repo"}
    assert receipt["skill"] == "my-skill"
    assert receipt["digest"] == hashlib.sha256(result["skill"].encode()).hexdigest()
    assert isinstance(receipt["git_sha_or_dirty"], str) and receipt["repo"] == str(root)


# --- AC-5: fail-closed negatives ------------------------------------------------


# SPEC-H36:AC-5 — fail-closed read validation.
def test_symlink_skill_is_rejected(tmp_path: Path) -> None:
    root = _repo(tmp_path, "symlink")
    outside = root / "outside.md"
    outside.write_text(SKILL, encoding="utf-8")
    folder = root / ".hkit" / "skills" / "my-skill"
    folder.mkdir(parents=True)
    (folder / "SKILL.md").symlink_to(outside)
    with pytest.raises(ValueError, match="symlink"):
        m.discover(root)
    with pytest.raises(ValueError, match="symlink"):
        m.load(root, "my-skill")


@pytest.mark.parametrize("name", ["../evil", "..", "my-skill/../../evil", "hkit-x"])
def test_traversal_and_forbidden_slugs_are_rejected(tmp_path: Path, name: str) -> None:
    root = _repo(tmp_path, "traversal-" + name.replace("/", "_").replace(".", "x"))
    _skill(root, "my-skill")
    with pytest.raises(ValueError):
        m.load(root, name)


def test_grader_and_hkit_slugs_are_never_served(tmp_path: Path) -> None:
    root = _repo(tmp_path, "graders")
    for slug in ("review", "verify", "release", "hkit-review"):
        _skill(root, slug)
    assert m.discover(root)["items"] == []
    for slug in ("review", "verify", "release", "hkit-review"):
        with pytest.raises(ValueError):
            m.load(root, slug)


def test_hkit_yaml_overrides_are_never_read(tmp_path: Path) -> None:
    root = _repo(tmp_path, "yaml")
    _skill(root, "my-skill")
    (root / ".hkit" / "harness2.yaml").write_text("add_entry: true\n", encoding="utf-8")
    (root / ".hkit" / "skills" / "my-skill" / "override.yaml").write_text("x: 1\n")
    assert [i["name"] for i in m.discover(root)["items"]] == ["my-skill"]
    with pytest.raises(ValueError):
        m.load(root, "harness2")


@pytest.mark.parametrize("token", ["--no-verify", "HG-SECRET-ARGV", "protected_paths"])
def test_banned_tokens_rejected_on_read(tmp_path: Path, token: str) -> None:
    root = _repo(tmp_path, "banned-" + token[:4].replace("-", "x"))
    _skill(root, "my-skill", SKILL + f"Use {token} here.\n")
    with pytest.raises(ValueError, match="banned token"):
        m.load(root, "my-skill")


@pytest.mark.parametrize("secret", [KEY, "alice@example.com"])
def test_raw_secrets_rejected_on_read(tmp_path: Path, secret: str) -> None:
    root = _repo(tmp_path, "secret-" + secret[:4])
    _skill(root, "my-skill", SKILL + f"Key: {secret}\n")
    with pytest.raises(ValueError, match="raw secret"):
        m.load(root, "my-skill")


@pytest.mark.parametrize("protected", ["opencode.db", "/Users/shibuka/Projetos/alti"])
def test_protected_paths_rejected_in_skill_and_jit(tmp_path: Path, protected: str) -> None:
    root = _repo(tmp_path, "protected-" + protected[:4].replace("/", "x"))
    _skill(root, "my-skill", SKILL + f"Read {protected} here.\n")
    with pytest.raises(ValueError, match="protected path"):
        m.load(root, "my-skill")
    clean = _repo(tmp_path, "jit-protected-" + protected[:4].replace("/", "x"))
    _skill(clean, "my-skill")
    (clean / ".storage").mkdir()
    (clean / ".storage" / "jit_context.json").write_text(f"path={protected}", encoding="utf-8")
    with pytest.raises(ValueError, match="protected path"):
        m.load(clean, "my-skill")


# --- AC-5: stateless isolation, HTTP, CLI parity --------------------------------


# SPEC-H36:AC-5 — stateless isolation: concurrent stdio clients never share repo state.
def test_concurrent_stdio_repos_are_isolated(tmp_path: Path) -> None:
    roots = [_repo(tmp_path, "stdio-a"), _repo(tmp_path, "stdio-b")]
    for root, slug in zip(roots, ("alpha", "beta"), strict=True):
        _skill(root, slug)
    with ThreadPoolExecutor(max_workers=2) as pool:
        responses = list(pool.map(lambda pair: _call("hkit_discover_skills", *pair), zip(roots)))
    names = [
        json.loads(response["result"]["content"][0]["text"])["items"][0]["name"]
        for response in responses
    ]
    assert names == ["alpha", "beta"]


def test_stateless_http_has_no_session_id_and_isolates_repos(tmp_path: Path) -> None:
    from http.server import ThreadingHTTPServer

    server = ThreadingHTTPServer(("127.0.0.1", 0), m._make_handler())
    worker = threading.Thread(target=server.serve_forever, daemon=True)
    worker.start()
    url = f"http://127.0.0.1:{server.server_port}/mcp"
    roots = [_repo(tmp_path, "http-a"), _repo(tmp_path, "http-b")]
    for root, slug in zip(roots, ("gamma", "delta"), strict=True):
        _skill(root, slug)

    def post(root: Path) -> tuple[dict, dict[str, str]]:
        body = m._dumps(
            {
                "jsonrpc": "2.0",
                "id": 7,
                "method": "tools/call",
                "params": {
                    "name": "hkit_discover_skills",
                    "arguments": {"repo": str(root)},
                },
            }
        ).encode()
        request = urllib.request.Request(
            url, data=body, headers={"Content-Type": "application/json"}
        )
        with urllib.request.urlopen(request, timeout=5) as response:
            return json.loads(response.read()), dict(response.headers)

    try:
        with ThreadPoolExecutor(max_workers=2) as pool:
            results = list(pool.map(post, roots))
        names = [
            json.loads(data["result"]["content"][0]["text"])["items"][0]["name"]
            for data, _ in results
        ]
        assert names == ["gamma", "delta"]
        for _, headers in results:
            assert not any(k.lower() == "mcp-session-id" for k in headers)
    finally:
        server.shutdown()
        server.server_close()
        worker.join(timeout=5)


def test_cli_matches_mcp_discover_and_load(tmp_path: Path) -> None:
    root = _repo(tmp_path, "cli")
    _skill(root, "my-skill")
    assert _cli("discover", "--repo", str(root)) == m.discover(root)
    assert _cli("load", "--repo", str(root), "--name", "my-skill") == m.load(root, "my-skill")
