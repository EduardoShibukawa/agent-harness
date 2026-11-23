"""Web UI layering (web/ARCHITECTURE.md, plan §2), checked statically like ARCH-32:

- a feature imports another feature only through its public ``index.ts``;
- only ``web/src/lib/api/`` touches the network (``fetch``, XHR, beacons, sockets);
- ``components/`` (ui + domain) are pure: they import no feature and not ``lib/api``;
- ``dangerouslySetInnerHTML`` appears nowhere (text-only rendering);
- ``web/index.html`` keeps the CSP shape: no inline script, no external script or stylesheet.
"""

from __future__ import annotations

import re
from pathlib import Path, PurePosixPath

import pytest

ROOT = Path(__file__).resolve().parents[2]
WEB = ROOT / "web"
SRC = WEB / "src"

pytestmark = pytest.mark.lint

SOURCE_SUFFIXES = {".ts", ".tsx"}
IMPORT_RE = re.compile(
    r"""(?:^|[\s;])(?:import|export)\s+(?:type\s+)?(?:[^'";]*?\sfrom\s*)?['"]([^'"]+)['"]"""
    r"""|\bimport\(\s*['"]([^'"]+)['"]\s*\)""",
    re.MULTILINE,
)
NETWORK_RE = re.compile(
    r"(?<![\w.])fetch\s*\(|\.fetch\s*\(|\bXMLHttpRequest\b|\bsendBeacon\b|\bnew\s+(?:EventSource|WebSocket)\b"
)
NETWORK_OWNER = "lib/api"


def _sources(src: Path) -> list[Path]:
    return sorted(p for p in src.rglob("*") if p.suffix in SOURCE_SUFFIXES and "node_modules" not in p.parts)


def _strip_comments(text: str) -> str:
    text = re.sub(r"/\*.*?\*/", "", text, flags=re.DOTALL)
    return re.sub(r"(^|[^:])//[^\n]*", r"\1", text)


def _rel(src: Path, path: Path) -> PurePosixPath:
    return PurePosixPath(path.relative_to(src).as_posix())


def _resolve(src: Path, importer: Path, spec: str) -> PurePosixPath | None:
    """Module path relative to ``src`` (no extension), or None for packages (react, zod, …)."""
    if spec.startswith("@/"):
        target = PurePosixPath(spec[2:])
    elif spec.startswith("."):
        joined = (importer.parent / spec).resolve()
        try:
            target = PurePosixPath(joined.relative_to(src.resolve()).as_posix())
        except ValueError:
            return PurePosixPath("../" + spec)  # escapes src/: flagged by the caller
    else:
        return None
    return target.with_suffix("") if target.suffix in SOURCE_SUFFIXES else target


def _imports(src: Path) -> list[tuple[PurePosixPath, PurePosixPath]]:
    found = []
    for path in _sources(src):
        text = _strip_comments(path.read_text(encoding="utf-8"))
        for match in IMPORT_RE.finditer(text):
            spec = match.group(1) or match.group(2)
            target = _resolve(src, path, spec)
            if target is not None:
                found.append((_rel(src, path), target))
    return found


def _feature(path: PurePosixPath) -> str | None:
    parts = path.parts
    return parts[1] if len(parts) >= 2 and parts[0] == "features" else None


def _is_feature_public(target: PurePosixPath) -> bool:
    parts = target.parts
    return len(parts) == 2 or (len(parts) == 3 and parts[2] == "index")


def cross_feature_violations(src: Path) -> list[str]:
    bad = []
    for importer, target in _imports(src):
        theirs = _feature(target)
        if theirs is None or theirs == _feature(importer):
            continue
        if not _is_feature_public(target):
            bad.append(f"{importer} -> {target} (import features/{theirs} only via its index.ts)")
    return bad


def network_violations(src: Path) -> list[str]:
    bad = []
    for path in _sources(src):
        rel = _rel(src, path)
        if rel.as_posix().startswith(NETWORK_OWNER + "/"):
            continue
        text = _strip_comments(path.read_text(encoding="utf-8"))
        if ".test." in path.name:
            # Tests may stub the global (vi.stubGlobal("fetch", …)) but never call the network.
            text = re.sub(r"""stubGlobal\(\s*['"]fetch['"]""", "", text)
        if NETWORK_RE.search(text):
            bad.append(f"{rel} uses the network directly (only {NETWORK_OWNER}/ may)")
    return bad


def component_purity_violations(src: Path) -> list[str]:
    bad = []
    for importer, target in _imports(src):
        if importer.parts[0] != "components":
            continue
        if target.parts and (target.parts[0] == "features" or target.as_posix().startswith(NETWORK_OWNER)):
            bad.append(f"{importer} -> {target} (components are pure: props in, no features, no lib/api)")
    return bad


def inner_html_violations(src: Path) -> list[str]:
    return [
        str(_rel(src, path)) for path in _sources(src) if "dangerouslySetInnerHTML" in path.read_text(encoding="utf-8")
    ]


def index_html_violations(index_html: Path) -> list[str]:
    html = index_html.read_text(encoding="utf-8")
    bad = []
    for attrs, body in re.findall(r"<script\b([^>]*)>(.*?)</script>", html, flags=re.DOTALL | re.IGNORECASE):
        if body.strip():
            bad.append("inline <script> body (CSP script-src 'self')")
        if re.search(r"""src\s*=\s*['"](?:https?:)?//""", attrs):
            bad.append(f"external script: {attrs.strip()}")
    if re.search(r"""<link\b[^>]*href\s*=\s*['"](?:https?:)?//""", html, flags=re.IGNORECASE):
        bad.append("external stylesheet/link")
    if re.search(r"\son[a-z]+\s*=", html, flags=re.IGNORECASE):
        bad.append("inline event handler attribute")
    return bad


# ---------------------------------------------------------------------------- the real web/ tree


def test_web_tree_exists() -> None:
    assert (SRC / "main.tsx").is_file(), "web/src/main.tsx is missing"
    assert (SRC / "features" / "payouts" / "index.ts").is_file(), "the reference feature (payouts) is missing"


def test_features_import_each_other_only_through_index() -> None:
    assert cross_feature_violations(SRC) == []


def test_only_lib_api_touches_the_network() -> None:
    assert network_violations(SRC) == []


def test_components_import_no_features_and_no_api() -> None:
    assert component_purity_violations(SRC) == []


def test_no_dangerously_set_inner_html_anywhere() -> None:
    assert inner_html_violations(SRC) == []
    assert "dangerouslySetInnerHTML" not in (WEB / "index.html").read_text(encoding="utf-8")


def test_index_html_keeps_the_csp_shape() -> None:
    assert index_html_violations(WEB / "index.html") == []


def test_biome_forbids_inner_html() -> None:
    biome = (WEB / "biome.json").read_text(encoding="utf-8")
    assert re.search(r'"noDangerouslySetInnerHtml"\s*:\s*"error"', biome)


# ---------------------------------------------------------------- the checks catch real violations


def _write(root: Path, rel: str, text: str) -> None:
    path = root / rel
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def test_checks_flag_synthetic_violations(tmp_path: Path) -> None:
    src = tmp_path / "src"
    _write(src, "features/a/index.ts", 'export { A } from "./components/A";\n')
    _write(src, "features/a/components/A.tsx", 'import { x } from "@/features/b/api";\nexport const A = 1;\n')
    _write(src, "features/a/ok.ts", 'import { b } from "@/features/b";\nimport { c } from "../b/index";\n')
    _write(src, "features/b/index.ts", "export const b = 1;\n")
    _write(src, "features/b/api.ts", 'export const x = () => fetch("/api");\n')
    _write(src, "lib/api/client.ts", 'export const y = () => fetch("/api");\n')
    _write(src, "lib/api/fine.test.ts", 'vi.stubGlobal("fetch", vi.fn());\n')
    _write(src, "components/domain/Bad.tsx", 'import { b } from "@/features/b";\nimport { r } from "../../lib/api";\n')
    _write(src, "components/ui/Html.tsx", "export const H = () => <div dangerouslySetInnerHTML={{__html: ''}} />;\n")
    _write(src, "app/refetch.ts", "query.refetch(); // fetch( in a comment is fine\n")

    assert cross_feature_violations(src) == [
        "features/a/components/A.tsx -> features/b/api (import features/b only via its index.ts)"
    ]
    assert network_violations(src) == ["features/b/api.ts uses the network directly (only lib/api/ may)"]
    assert len(component_purity_violations(src)) == 2
    assert inner_html_violations(src) == ["components/ui/Html.tsx"]

    html = tmp_path / "index.html"
    html.write_text(
        '<script>alert(1)</script><script src="https://cdn.example/x.js"></script>'
        '<link rel="stylesheet" href="//fonts.example/x.css"><body onload="x()">',
        encoding="utf-8",
    )
    assert len(index_html_violations(html)) == 4
