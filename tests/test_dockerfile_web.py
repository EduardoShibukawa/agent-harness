"""Docker web-bundle build contract (wave-5 ``x2-docker-web``).

The browser workspace is compiled in a dedicated Node build stage and only its
``web/dist/`` output is copied into the final chat image. These static assertions
guard that contract without needing a Docker daemon: a regression that reintroduces
Node at runtime, or ships a stale host ``node_modules``/``dist``, fails fast.
"""

from __future__ import annotations

import re
import tomllib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
DOCKERFILE = ROOT / "Dockerfile"
DOCKERIGNORE = ROOT / ".dockerignore"
MISE = ROOT / "mise.toml"

FINAL_STAGES = ("etl", "toolbox", "chat")


def _dockerfile() -> str:
    return DOCKERFILE.read_text(encoding="utf-8")


def _stages(text: str) -> dict[str, list[str]]:
    """Map each stage name to its instruction lines (the FROM line included)."""
    stages: dict[str, list[str]] = {}
    current: str | None = None
    for line in text.splitlines():
        match = re.match(r"^FROM\s+(\S+)\s+AS\s+(\S+)", line, re.IGNORECASE)
        if match:
            current = match.group(2).lower()
            stages[current] = [line]
        elif current is not None and line.strip():
            stages[current].append(line)
    return stages


def _mise_version(tool: str) -> str:
    return str(tomllib.loads(MISE.read_text(encoding="utf-8"))["tools"][tool])


def _node_stages(stages: dict[str, list[str]]) -> list[str]:
    return [name for name, lines in stages.items() if re.match(r"^FROM\s+node:", lines[0], re.IGNORECASE)]


def test_node_web_builder_stage_exists_with_exact_tag() -> None:
    stages = _stages(_dockerfile())
    assert set(_node_stages(stages)) == {"web-builder"}, "the only Node stage must be the web builder"
    from_line = stages["web-builder"][0]
    assert from_line.split()[1].startswith(f"node:{_mise_version('node')}-slim@sha256:"), from_line
    assert "@sha256:" in from_line, "pin an exact tag and a digest (SPEC-006 / test_container_contracts)"


def test_pnpm_installed_via_npm_at_pinned_version() -> None:
    body = "\n".join(_stages(_dockerfile())["web-builder"])
    version = re.escape(_mise_version("pnpm"))
    assert re.search(rf"npm\s+install\s+(?:--global|-g)\s+pnpm@{version}\b", body), body
    assert "corepack" not in body.lower(), "Node 26 ships without corepack"


def test_frozen_lockfile_install_and_build() -> None:
    web_stage = _stages(_dockerfile())["web-builder"]
    body = "\n".join(web_stage)
    assert re.search(r"pnpm\s+install\s+--frozen-lockfile", body), body
    assert re.search(r"pnpm\s+build\b", body), body
    # The manifest and lockfile are copied before the install so the layer caches.
    lines = [n for n, line in enumerate(web_stage) if "web/package.json" in line and "pnpm-lock.yaml" in line]
    install = [n for n, line in enumerate(web_stage) if "pnpm install" in line]
    assert lines and install and lines[0] < install[0], "lockfile must precede pnpm install"


def test_web_builder_stamps_the_commit_into_the_bundle() -> None:
    """ATR-P07: `pnpm build` must see QB_BUILD_SHA so `/web/build.json` names the deployed commit.

    `scripts/k8s_bootstrap.py push` passes `--build-arg BUILD_REVISION=<sha>`; vite (web/vite.config.ts)
    reads `QB_BUILD_SHA` first. A web-builder without the ARG/ENV pair ships `sha=unknown` and the
    preprod evidence can never match HEAD.
    """
    body = "\n".join(_stages(_dockerfile())["web-builder"])
    assert re.search(r"^ARG\s+BUILD_REVISION=unknown$", body, re.MULTILINE), body
    assert re.search(r"^ENV\s+QB_BUILD_SHA=\$\{BUILD_REVISION\}$", body, re.MULTILINE), body
    # The stamp must be in place before the build runs, or vite bakes the default.
    lines = [n for n, line in enumerate(body.splitlines()) if re.match(r"^(ARG BUILD_REVISION|ENV QB_BUILD_SHA)", line)]
    build = [n for n, line in enumerate(body.splitlines()) if re.search(r"pnpm build\b", line)]
    assert lines and build and max(lines) < build[0], "QB_BUILD_SHA must be set before pnpm build"


def test_final_stages_have_no_node() -> None:
    stages = _stages(_dockerfile())
    for name in FINAL_STAGES:
        assert name in stages, f"missing final stage {name}"
        body = "\n".join(stages[name])
        assert not re.match(r"^FROM\s+node:", stages[name][0], re.IGNORECASE), name
        assert not re.search(r"\b(node|nodejs|npm|pnpm|yarn|npx|corepack)\b", body, re.IGNORECASE), name
        assert "node_modules" not in body, name


def test_only_web_dist_is_copied_from_builder_into_chat() -> None:
    stages = _stages(_dockerfile())
    chat_copies = [line for line in stages["chat"] if re.search(r"COPY\s+--from=web-builder", line, re.IGNORECASE)]
    assert chat_copies, "chat must copy the built bundle from the web stage"
    for line in chat_copies:
        assert re.search(r"/app/web/dist/?\s+.*web/dist/?\s*$", line), line
        assert "node_modules" not in line, line
    # src/config.py serves the SPA from BASE_DIR / "web" / "dist".
    assert any("./web/dist/" in line for line in chat_copies), chat_copies


def test_dockerignore_allows_sources_but_excludes_host_artifacts() -> None:
    ignore = DOCKERIGNORE.read_text(encoding="utf-8")
    assert "!web/" in ignore, "web sources must enter the build context"
    assert "!web/**" in ignore
    assert "web/node_modules" in ignore, "host node_modules must never enter the build context"
    assert "web/dist" in ignore, "host dist must never enter the build context"
