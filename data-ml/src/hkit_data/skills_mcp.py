"""Stateless 2026-07-28 2-tool progressive skills MCP + ``hkit-skills`` CLI (SPEC-H36).

Stdlib-only: ``hkit_data.*`` imports are deferred until a repo actually has skills.
Each request carries its own ``repo``: no sessions, no host config, no LLMs.
"""

from __future__ import annotations

import hashlib
import json
import sys
from datetime import UTC, datetime
from pathlib import Path
from typing import Any

PROTOCOL = "2026-07-28"
MAX_ITEMS = 15
DISCOVER_CAP = 1536
LOAD_CAP = 8192
SKILL_CAP = 6000
DESC_CAP = 80
RECEIPT = ".storage/harness/skills_mcp_loads.jsonl"
_COMPACT = (",", ":")
Repo = str | Path
Paths = list[str] | None

# Compact literals keep tools/list at an O(1), <=400-token turn-1 cost.
_TOOLS = json.loads(
    '[{"name":"hkit_discover_skills","description":"List project skills (read-only)."'
    ',"inputSchema":{"type":"object","required":["repo"],"properties":{"repo":'
    '{"type":"string"},"query":{"type":"string"},"changed_paths":{"type":"array"'
    ',"items":{"type":"string"}}}}},{"name":"hkit_load_skill","description":'
    '"Load one validated skill.","inputSchema":{"type":"object","required":'
    '["repo","name"],"properties":{"repo":{"type":"string"},"name":'
    '{"type":"string"},"changed_paths":{"type":"array","items":{"type":"string"}}}}}]'
)


def _dumps(value: Any) -> str:
    return json.dumps(value, separators=_COMPACT, ensure_ascii=True)


def _deps() -> tuple[Any, ...]:
    """Defer heavy imports until a repo actually has project skills."""
    from hkit_data import surface
    from hkit_data.evidence import assert_no_protected_paths as clean_paths
    from hkit_data.medallion import redact_text

    return surface, surface.read_tree, surface.validate_tree, redact_text, clean_paths


def _valid_tree(repo: Path) -> dict[str, str]:
    module, read, validate, _, _ = _deps()
    spec = module.SurfaceSpec.PROJECT_SKILLS
    tree = read(spec, repo)
    if violations := validate(spec, tree):
        raise ValueError("; ".join(violations))
    return tree


def _tokens(query: str | None, changed_paths: Paths) -> list[str]:
    text = " ".join([query or "", *(changed_paths or [])]).lower()
    words = text.replace("/", " ").replace("-", " ").replace("_", " ").split()
    return [word for word in words if len(word) > 1]


def discover(repo: Repo, query: str | None = None, changed_paths: Paths = None) -> dict:
    """Return a bounded skill index; $0 cost and no imports when skills are absent."""
    root = Path(repo)
    if not (root / ".hkit" / "skills").is_dir():
        return {"items": [], "truncated": False}
    tokens = _tokens(query, changed_paths)
    frontmatter = _deps()[0]._frontmatter
    ranked: list[tuple[int, dict]] = []
    for path, text in sorted(_valid_tree(root).items()):
        name = path.split("/")[2]
        desc = frontmatter(text).get("description", "")[:DESC_CAP]
        score = sum(t in (name + " " + desc).lower() for t in tokens) if tokens else 1
        if score:
            ranked.append((score, {"name": name, "description": desc}))
    ranked.sort(key=lambda row: (-row[0], row[1]["name"]))
    items = [row[1] for row in ranked[:MAX_ITEMS]]
    payload = {"items": items, "truncated": len(ranked) > MAX_ITEMS}
    while items and len(_dumps(payload)) > DISCOVER_CAP:
        items.pop()
        payload = {"items": items, "truncated": True}
    if len(_dumps(payload)) > DISCOVER_CAP:
        raise ValueError("discover payload exceeds cap")
    return payload


def _jit_slice(root: Path, cap: int, redact: Any, assert_clean: Any, tokens: list[str]) -> str:
    path = root / ".storage" / "jit_context.json"
    if not path.is_file() or path.is_symlink():
        return ""
    with path.open(encoding="utf-8") as handle:
        clean, _ = redact(handle.read(LOAD_CAP * 2))
    assert_clean(clean)
    if tokens:
        lines = [line for line in clean.splitlines() if any(t in line.lower() for t in tokens)]
        if lines:
            clean = "\n".join(lines)
    return clean[:cap]


def _git_state(repo: Path) -> str:
    import subprocess

    def run(*args: str) -> str:
        try:
            return subprocess.run(
                ["git", "-C", str(repo), *args],
                capture_output=True,
                text=True,
                check=False,
                timeout=5,
            ).stdout.strip()
        except (OSError, subprocess.SubprocessError):
            return ""

    sha, dirty = run("rev-parse", "HEAD"), run("status", "--porcelain")
    if len(sha) < 7:
        return "dirty" if dirty else "0000000"
    return sha + ("-dirty" if dirty else "")


def _receipt(repo: Path, name: str, skill: str) -> None:
    row = {
        "timestamp_utc": datetime.now(UTC).strftime("%Y-%m-%dT%H:%M:%SZ"),
        "skill": name,
        "digest": hashlib.sha256(skill.encode("utf-8")).hexdigest(),
        "git_sha_or_dirty": _git_state(repo),
        "repo": str(repo),
    }
    target = repo / RECEIPT
    target.parent.mkdir(parents=True, exist_ok=True)
    with target.open("a", encoding="utf-8") as handle:
        handle.write(_dumps(row) + "\n")


def load(repo: Repo, name: str, changed_paths: Paths = None) -> dict:
    """Return a validated, redacted skill plus a bounded JIT-context slice."""
    root = Path(repo)
    if not (root / ".hkit" / "skills").is_dir():
        raise ValueError("no project skills")
    tree = _valid_tree(root)
    path = f".hkit/skills/{name}/SKILL.md"
    if path not in tree:
        raise ValueError(f"skill not found or invalid: {name}")
    _, _, _, redact, assert_clean = _deps()
    skill, _ = redact(tree[path])
    skill = skill[:SKILL_CAP]
    jit = _jit_slice(root, LOAD_CAP, redact, assert_clean, _tokens(None, changed_paths))
    payload = {"name": name, "skill": skill, "jit_context": jit}
    while len(_dumps(payload)) > LOAD_CAP and jit:
        jit = jit[: len(jit) // 2]
        payload["jit_context"] = jit
    if len(_dumps(payload)) > LOAD_CAP:
        raise ValueError("load payload exceeds cap")
    _receipt(root, name, skill)
    return payload


def _reply(rid: Any, **payload: Any) -> dict:
    return {"jsonrpc": "2.0", "id": rid, **payload}


def _text(text: str, error: bool = False) -> dict:
    out: dict = {"content": [{"type": "text", "text": text}]}
    return {**out, "isError": True} if error else out


def _call(rid: Any, params: dict) -> dict:
    args = params.get("arguments") or {}
    if not isinstance(args, dict):
        return _reply(rid, error={"code": -32602, "message": "arguments must be an object"})
    repo = args.get("repo")
    if not isinstance(repo, str) or not repo:
        return _reply(rid, error={"code": -32602, "message": "repo is required"})
    name = params.get("name")
    try:
        if name == "hkit_discover_skills":
            payload = discover(repo, args.get("query"), args.get("changed_paths"))
        elif name == "hkit_load_skill":
            skill = args.get("name")
            if not isinstance(skill, str) or not skill:
                return _reply(rid, error={"code": -32602, "message": "name is required"})
            payload = load(repo, skill, args.get("changed_paths"))
        else:
            return _reply(rid, error={"code": -32602, "message": f"unknown tool: {name}"})
    except (ValueError, OSError, UnicodeError) as exc:
        return _reply(rid, result=_text(f"error: {exc}", error=True))
    return _reply(rid, result=_text(_dumps(payload)))


def dispatch(request: Any) -> dict | None:
    """Stateless JSON-RPC 2.0 dispatch; notifications return no response."""
    if not isinstance(request, dict) or request.get("jsonrpc") != "2.0":
        return _reply(None, error={"code": -32600, "message": "invalid request"})
    rid, method = request.get("id"), request.get("method")
    if method == "initialize":
        return _reply(
            rid,
            result={
                "protocolVersion": PROTOCOL,
                "capabilities": {"tools": {}},
                "serverInfo": {"name": "hkit-skills", "version": "0.1.0"},
            },
        )
    if method in ("notifications/initialized", "notifications/cancelled"):
        return None
    if method == "tools/list":
        return _reply(rid, result={"tools": _TOOLS})
    if method == "tools/call":
        return _call(rid, request.get("params") or {})
    return _reply(rid, error={"code": -32601, "message": f"unknown method: {method}"})


def _run_stdio() -> None:
    for line in sys.stdin:
        if not line.strip():
            continue
        try:
            response = dispatch(json.loads(line))
        except json.JSONDecodeError:
            response = _reply(None, error={"code": -32700, "message": "parse error"})
        if response is not None:
            sys.stdout.write(_dumps(response) + "\n")
            sys.stdout.flush()


def _make_handler() -> Any:
    from http.server import BaseHTTPRequestHandler

    class Handler(BaseHTTPRequestHandler):
        def do_POST(self) -> None:
            if self.path.split("?", 1)[0] != "/mcp":
                self.send_error(404)
                return
            length = int(self.headers.get("Content-Length") or 0)
            try:
                response = dispatch(json.loads(self.rfile.read(min(length, 1_000_000))))
            except (json.JSONDecodeError, UnicodeDecodeError):
                response = _reply(None, error={"code": -32700, "message": "parse error"})
            if response is None:
                response = _reply(None, error={"code": -32600, "message": "notification"})
            data = _dumps(response).encode("utf-8")
            self.send_response(200)
            self.send_header("Content-Type", "application/json")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            self.wfile.write(data)

        def log_message(self, *args: Any) -> None:
            pass

    return Handler


def _run_http(address: str) -> None:
    from http.server import ThreadingHTTPServer

    host, _, port = address.partition(":")
    ThreadingHTTPServer((host, int(port or 0)), _make_handler()).serve_forever()


def main_cli(argv: list[str] | None = None) -> None:
    import argparse

    parser = argparse.ArgumentParser(description="hkit project skills (read-only)")
    sub = parser.add_subparsers(dest="command", required=True)
    for command in ("discover", "load"):
        child = sub.add_parser(command)
        child.add_argument("--repo", required=True)
        child.add_argument("--changed-paths", nargs="*", default=[])
        if command == "discover":
            child.add_argument("--query")
        else:
            child.add_argument("--name", required=True)
    transport = sub.add_parser("mcp")
    transport.add_argument("--http")
    args = parser.parse_args(argv)
    if args.command == "mcp":
        main_mcp(["--http", args.http] if args.http else [])
        return
    payload = (
        discover(args.repo, args.query, args.changed_paths)
        if args.command == "discover"
        else load(args.repo, args.name, args.changed_paths)
    )
    sys.stdout.write(_dumps(payload) + "\n")


def main_mcp(argv: list[str] | None = None) -> None:
    args = list(sys.argv[1:] if argv is None else argv)
    if len(args) == 2 and args[0] == "--http":
        _run_http(args[1])
    else:
        _run_stdio()
