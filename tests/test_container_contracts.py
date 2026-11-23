"""Offline contract checks for the hardened multi-stage containers (ADR-006, SPEC-006 §1, ATR-K01/K02).

These tests never need Docker: they read `Dockerfile`, `.dockerignore`, `docker-compose.yml` and
`pyproject.toml` as text and assert the delivery contract. Set `QUELBROOK_DOCKER_CONTRACT=1` (and have
a usable Docker daemon) to also build and inspect the three images in `test_live_*`.
"""

from __future__ import annotations

import os
import re
import shutil
import subprocess
import time
import tomllib
from pathlib import Path

import pytest

ROOT = Path(__file__).resolve().parents[1]
DOCKERFILE = (ROOT / "Dockerfile").read_text(encoding="utf-8")
DOCKERIGNORE = (ROOT / ".dockerignore").read_text(encoding="utf-8")
COMPOSE = (ROOT / "docker-compose.yml").read_text(encoding="utf-8")
PYPROJECT = tomllib.loads((ROOT / "pyproject.toml").read_text(encoding="utf-8"))

_FROM = re.compile(r"^FROM\s+(?:--platform=[^\s]+\s+)?([^\s]+)\s+AS\s+([A-Za-z0-9_.-]+)\s*$", re.MULTILINE)


def _stages() -> dict[str, str]:
    """Map every named Dockerfile stage to the instructions that belong to it."""
    matches = list(_FROM.finditer(DOCKERFILE))
    stages: dict[str, str] = {}
    for index, match in enumerate(matches):
        start = match.end()
        end = matches[index + 1].start() if index + 1 < len(matches) else len(DOCKERFILE)
        stages[match.group(2)] = DOCKERFILE[start:end]
    return stages


STAGES = _stages()


def _instructions(stage: str) -> list[str]:
    return [line.strip() for line in STAGES[stage].splitlines() if line.strip() and not line.strip().startswith("#")]


# --- Dockerfile structure -----------------------------------------------------------------------


def test_the_etl_dockerfile_is_consolidated_into_the_single_multistage_file() -> None:
    assert not (ROOT / "Dockerfile.etl").exists(), "Dockerfile.etl must not shadow the multi-stage Dockerfile"
    assert {"etl", "toolbox", "chat"} <= set(STAGES), sorted(STAGES)


def test_every_base_image_pins_both_a_version_and_a_sha256_digest() -> None:
    from_lines = [line for line in DOCKERFILE.splitlines() if line.startswith("FROM ")]
    assert len(from_lines) >= 3
    internal = set(STAGES)
    external = [line for line in from_lines if line.split()[1] not in internal]
    assert len(external) >= 2
    for line in external:
        assert "@sha256:" in line, f"base image is not digest-pinned: {line}"
    assert any("ghcr.io/astral-sh/uv:0.13.7@sha256:" in line for line in external)
    python_bases = [line for line in external if "python:3.13-slim-bookworm@sha256:" in line]
    assert python_bases, "the runtime stage must pin python:3.13-slim-bookworm by digest"


def test_the_dependency_layers_use_a_cache_mount_bytecode_and_no_readme() -> None:
    assert "UV_COMPILE_BYTECODE=1" in DOCKERFILE
    assert "UV_LINK_MODE=copy" in DOCKERFILE
    assert "COPY README" not in DOCKERFILE, "README must not enter the dependency layer (cache busting)"
    for stage in ("deps-etl", "deps-toolbox", "deps-chat"):
        body = STAGES[stage]
        assert "COPY pyproject.toml uv.lock ./" in body, stage
        assert "uv sync --frozen --no-install-project" in body, stage
        sync_line = next(line for line in body.splitlines() if "uv sync" in line)
        assert "--mount=type=cache,target=/root/.cache/uv" in body, stage
        assert "--no-default-groups" in sync_line, stage
        assert "--group etl" in sync_line or "--group runtime" in sync_line, stage


def _sync_groups(stage: str) -> set[str]:
    sync_line = next(line for line in STAGES[stage].splitlines() if "uv sync" in line).split()
    return {sync_line[i + 1] for i, token in enumerate(sync_line) if token == "--group"}


def test_each_target_installs_exactly_its_dependency_groups() -> None:
    """Phase 1 x Phase 2: toolbox and chat must carry the OTel exporter so `common/tracing.py` can ship
    spans to Jaeger; Langfuse stays in chat only and the ETL image stays minimal."""
    assert _sync_groups("deps-etl") == {"etl"}
    assert _sync_groups("deps-toolbox") == {"runtime", "otel"}
    assert _sync_groups("deps-chat") == {"runtime", "otel", "tracing"}
    assert "COPY --from=deps-etl /app/.venv /app/.venv" in STAGES["etl"]
    assert "COPY --from=deps-toolbox /app/.venv /app/.venv" in STAGES["toolbox"]
    assert "COPY --from=deps-chat /app/.venv /app/.venv" in STAGES["chat"]


def test_the_final_stages_are_slim_python_images_without_uv_or_a_build_cache() -> None:
    base_from = next(
        line for line in DOCKERFILE.splitlines() if line.startswith("FROM ") and line.endswith("AS python-base")
    )
    assert "python:3.13-slim-bookworm@sha256:" in base_from and "ghcr.io/astral-sh/uv" not in base_from
    for target in ("etl", "toolbox", "chat"):
        from_line = next(
            line for line in DOCKERFILE.splitlines() if line.startswith("FROM ") and line.endswith(f"AS {target}")
        )
        assert from_line == "FROM python-base AS " + target, f"{target} must inherit the slim python base: {from_line}"
        body = STAGES[target]
        assert "COPY --from=uv-src" not in body, f"{target} must not carry the uv binary"
        assert "uv sync" not in body, f"{target} must not run uv"
        assert "/root/.cache" not in body, f"{target} must not carry a build cache"


def test_every_target_runs_as_numeric_uid_1000_and_uses_a_writable_tmp() -> None:
    for target in ("etl", "toolbox", "chat"):
        body = STAGES[target]
        assert "USER 1000:1000" in body, target
        assert "USER app" not in body, f"{target} must use a numeric user (K8s runAsNonRoot)"
        for env in ("HOME=/tmp", "TMPDIR=/tmp", "PYTHONDONTWRITEBYTECODE=1", "PYTHONUNBUFFERED=1"):
            assert env in DOCKERFILE, env
    assert "groupadd --gid 1000 app" in STAGES["python-base"]
    assert "useradd --uid 1000 --gid 1000" in STAGES["python-base"]


def test_oci_labels_are_parameterised_by_build_args() -> None:
    for target in ("etl", "toolbox", "chat"):
        body = STAGES[target]
        assert "ARG BUILD_REVISION=dev" in body, target
        assert "ARG BUILD_VERSION=0.1.0" in body, target
        for label in (
            "org.opencontainers.image.source",
            "org.opencontainers.image.revision",
            "org.opencontainers.image.version",
        ):
            assert label in body, (target, label)


def test_etl_copies_only_the_etl_package() -> None:
    body = STAGES["etl"]
    copies = [line for line in _instructions("etl") if line.startswith("COPY ") and "--from=" not in line]
    assert copies == ["COPY etl/ ./etl/"], copies
    assert 'CMD ["/app/.venv/bin/python", "-m", "etl.pipeline"]' in body
    assert "EXPOSE" not in body


def test_toolbox_copies_only_common_and_altpay() -> None:
    body = STAGES["toolbox"]
    copies = [line for line in _instructions("toolbox") if line.startswith("COPY ") and "--from=" not in line]
    assert copies == ["COPY common/ ./common/", "COPY altpay/ ./altpay/"], copies
    assert "EXPOSE 8001" in body
    assert "http://127.0.0.1:8001/health" in body
    assert '"altpay.app:app"' in body and "--port" in body and '"8001"' in body
    assert "--timeout-graceful-shutdown" in body and '"15"' in body


def test_chat_copies_only_the_product_surface_and_the_policy_corpus() -> None:
    body = STAGES["chat"]
    copies = [line for line in _instructions("chat") if line.startswith("COPY ") and "--from=" not in line]
    assert copies == [
        "COPY common/ ./common/",
        "COPY altpay/ ./altpay/",
        "COPY src/ ./src/",
        "COPY docs/concepts/ ./docs/concepts/",
        "COPY docs/specs/ ./docs/specs/",
    ], copies
    for excluded in ("COPY data/", "COPY etl/", "COPY docs/design/", "COPY docs/governance/"):
        assert excluded not in body, excluded
    assert "EXPOSE 8000" in body
    assert "http://127.0.0.1:8000/health" in body
    assert '"src.copilot.app:app"' in body and '"8000"' in body
    assert "--timeout-graceful-shutdown" in body and '"15"' in body


# --- .dockerignore allowlist --------------------------------------------------------------------


def _dockerignore_patterns() -> list[str]:
    return [line.strip() for line in DOCKERIGNORE.splitlines() if line.strip() and not line.strip().startswith("#")]


def test_dockerignore_denies_everything_then_allowlists_only_build_inputs() -> None:
    patterns = _dockerignore_patterns()
    assert patterns[0] == "*", patterns[:3]
    required = {
        "!pyproject.toml",
        "!uv.lock",
        "!common/",
        "!common/**",
        "!altpay/",
        "!altpay/**",
        "!src/",
        "!src/**",
        "!etl/",
        "!etl/**",
        "!docs/",
        "!docs/concepts/",
        "!docs/concepts/**",
        "!docs/specs/",
        "!docs/specs/**",
    }
    assert required <= set(patterns), sorted(required - set(patterns))
    assert not any(pattern.startswith("!data") for pattern in patterns), "data/ must never enter the build context"
    for excluded in ("*.py[cod]", "__pycache__", ".DS_Store"):
        assert any(pattern.endswith(excluded) for pattern in patterns), excluded


# --- docker-compose -----------------------------------------------------------------------------


_SERVICE_HEADER = re.compile(r"^  ([a-z][a-z0-9_-]*):\s*$", re.MULTILINE)


def _compose_service(name: str) -> str:
    headers = list(_SERVICE_HEADER.finditer(COMPOSE))
    for index, header in enumerate(headers):
        if header.group(1) == name:
            end = headers[index + 1].start() if index + 1 < len(headers) else len(COMPOSE)
            return COMPOSE[header.end() : end]
    raise AssertionError(f"compose service {name!r} not found")


def test_compose_builds_each_service_from_its_dockerfile_target() -> None:
    for service in ("etl", "toolbox", "chat"):
        block = _compose_service(service)
        assert "dockerfile: Dockerfile" in block, service
        assert f"target: {service}" in block, service


def test_compose_mounts_the_parent_medallion_directory_read_only() -> None:
    for service in ("toolbox", "chat"):
        block = _compose_service(service)
        assert "./.storage/medallion:/app/.storage/medallion:ro" in block, service
        assert "/app/.storage/medallion/gold" not in block, f"{service} must not mount the gold subpath"


def test_compose_hardens_the_service_containers() -> None:
    for service in ("toolbox", "chat"):
        block = _compose_service(service)
        for setting in ("read_only: true", "- /tmp", "cap_drop:", "- ALL", "no-new-privileges:true"):
            assert setting in block, (service, setting)


def test_compose_keeps_the_existing_network_boundaries() -> None:
    assert "8001:8001" not in COMPOSE, "the toolbox port must stay unpublished"
    assert '"127.0.0.1:${PORT:-8000}:8000"' in COMPOSE
    assert "./.storage/oltp-docker:/app/.storage/oltp" in COMPOSE
    assert "./.storage/oltp:/app/.storage/oltp" not in COMPOSE
    assert "./.storage/copilot-docker:/app/.storage/copilot" in COMPOSE


def test_compose_passes_the_otel_settings_to_chat_and_toolbox() -> None:
    """Both services get the (default-empty, so no-op) OTLP endpoint and a fixed per-service name."""
    for service, name in (("toolbox", "quellbrook-toolbox"), ("chat", "quellbrook-chat")):
        block = _compose_service(service)
        assert "OTEL_EXPORTER_OTLP_ENDPOINT: ${OTEL_EXPORTER_OTLP_ENDPOINT:-}" in block, service
        assert f"OTEL_SERVICE_NAME: {name}" in block, service
    assert "OTEL_" not in _compose_service("etl")


# --- dependency separation ---------------------------------------------------------------------


def _group(name: str) -> list[str]:
    return PYPROJECT["dependency-groups"][name]


def test_the_etl_dependency_group_is_exactly_the_minimal_etl_stack() -> None:
    assert sorted(_group("etl")) == ["duckdb==2.0.0", "python-dotenv==1.2.4"]
    forbidden = ("fastapi", "uvicorn", "langfuse", "httpx", "pyyaml", "pydantic")
    assert not any(dep.startswith(forbidden) for dep in _group("etl")), _group("etl")


def test_the_runtime_group_carries_the_web_stack_without_langfuse() -> None:
    runtime = _group("runtime")
    for required in ("fastapi==0.163.1", "uvicorn==0.54.0", "duckdb==2.0.0", "httpx==0.28.1"):
        assert required in runtime, required
    assert not any(dep.startswith("langfuse") for dep in runtime), "the runtime group must not carry Langfuse"


def test_the_otel_group_pins_the_locked_opentelemetry_exporter_stack() -> None:
    assert sorted(_group("otel")) == [
        "opentelemetry-api==1.45.2",
        "opentelemetry-exporter-otlp-proto-http==1.45.2",
        "opentelemetry-sdk==1.45.2",
    ]
    assert _group("tracing") == ["langfuse==5.2.0"]


def test_local_uv_sync_installs_the_product_groups_and_tracing_stays_opt_in() -> None:
    """`make sync` installs dev+runtime+otel; langfuse (tracing) is opt-in (`make eval-langfuse`,
    and the chat image's explicit `--group tracing`)."""
    default_groups = PYPROJECT["tool"]["uv"]["default-groups"]
    assert set(default_groups) == {"dev", "runtime", "otel"}, default_groups
    assert "tracing" not in default_groups, "langfuse must not land in every reviewer's venv (wave-4 item W4.1B)"
    assert PYPROJECT["project"]["dependencies"] == [], "per-target scope lives in dependency groups"


# --- optional live Docker checks ----------------------------------------------------------------


def _docker_enabled() -> bool:
    """Opt in with QUELBROOK_DOCKER_CONTRACT=1 (the legacy typo remains accepted for old CI jobs)."""
    enabled = os.environ.get("QUELLBROOK_DOCKER_CONTRACT") or os.environ.get("QUELBROOK_DOCKER_CONTRACT")
    return enabled == "1" and shutil.which("docker") is not None


def _docker(*args: str, timeout: int = 900, stdin: str | None = None) -> subprocess.CompletedProcess[str]:
    return subprocess.run(["docker", *args], capture_output=True, text=True, timeout=timeout, check=False, input=stdin)


def _importable(image: str, module: str) -> bool:
    probe = _docker(
        "run",
        "--rm",
        "--entrypoint",
        "/app/.venv/bin/python",
        image,
        "-c",
        f"import importlib, sys\ntry:\n    importlib.import_module('{module}')\nexcept ImportError:\n    sys.exit(7)",
    )
    assert probe.returncode in (0, 7), (image, module, probe.stderr)
    return probe.returncode == 0


pytestmark_live = pytest.mark.skipif(not _docker_enabled(), reason="set QUELBROOK_DOCKER_CONTRACT=1 with Docker up")


@pytestmark_live
def test_live_images_build_and_keep_the_target_boundaries() -> None:
    images = {}
    for target in ("etl", "toolbox", "chat"):
        images[target] = f"quellbrook-contract-{target}:test"
        built = _docker("build", "--target", target, "-t", images[target], str(ROOT))
        assert built.returncode == 0, built.stderr[-2000:]

    etl = _docker(
        "run",
        "--rm",
        "--entrypoint",
        "/app/.venv/bin/python",
        images["etl"],
        "-c",
        "import duckdb, etl.pipeline; print('ok')",
    )
    assert etl.returncode == 0, etl.stderr
    for missing in ("fastapi", "uvicorn", "langfuse"):
        probe = _docker(
            "run",
            "--rm",
            "--entrypoint",
            "/app/.venv/bin/python",
            images["etl"],
            "-c",
            f"import importlib.util as u; print(u.find_spec('{missing}') is None)",
        )
        assert probe.returncode == 0 and probe.stdout.strip() == "True", (missing, probe.stdout, probe.stderr)

    exporter = "opentelemetry.exporter.otlp.proto.http.trace_exporter"
    assert _importable(images["toolbox"], exporter), "toolbox cannot export OTel spans"
    assert _importable(images["toolbox"], "opentelemetry.sdk.trace")
    assert not _importable(images["toolbox"], "langfuse"), "toolbox must not install Langfuse"
    assert _importable(images["chat"], exporter), "chat cannot export OTel spans"
    assert _importable(images["chat"], "langfuse"), "chat keeps optional Langfuse tracing"
    for module in ("opentelemetry", "fastapi", "uvicorn", "langfuse"):
        assert not _importable(images["etl"], module), f"etl must not install {module}"
    stage_help = _docker("run", "--rm", images["etl"], "/app/.venv/bin/python", "-m", "etl.pipeline", "stage", "--help")
    assert stage_help.returncode == 0 and "reconcile-gate" in stage_help.stdout, stage_help.stderr

    for target in ("toolbox", "chat"):
        listing = _docker(
            "run", "--rm", "--entrypoint", "/bin/sh", images[target], "-c", "id -u; command -v uv || true; ls /app"
        )
        assert listing.returncode == 0, listing.stderr
        lines = listing.stdout.split()
        assert lines[0] == "1000", (target, lines)
        assert "uv" not in lines[1:], (target, lines)
        assert "data" not in lines[2:], (target, lines)
        if target == "toolbox":
            assert "src" not in lines[2:] and "docs" not in lines[2:], lines
        else:
            assert "docs" in lines[2:] and "etl" not in lines[2:], lines

    hadolint = subprocess.run(
        ["docker", "run", "--rm", "-i", "ghcr.io/hadolint/hadolint"],
        input=DOCKERFILE,
        capture_output=True,
        text=True,
        timeout=300,
        check=False,
    )
    assert hadolint.returncode == 0, hadolint.stdout + hadolint.stderr


@pytestmark_live
def test_live_services_boot_healthy_on_a_read_only_root_filesystem(tmp_path: Path) -> None:
    """ATR-K02 end to end: the etl image builds Gold from `data/` (read-only mount), then toolbox and chat
    pass /health under --read-only --cap-drop=ALL no-new-privileges, writable only on /tmp and their own
    storage directory, with the medallion mounted read-only (SPEC-006 section 1.2)."""
    hardened = ["--read-only", "--cap-drop=ALL", "--security-opt=no-new-privileges", "--tmpfs", "/tmp"]
    storage = {name: tmp_path / name for name in ("medallion", "oltp", "copilot")}
    for directory in storage.values():
        directory.mkdir()
        directory.chmod(0o777)  # the containers run as uid 1000, not as the host user
    images = {target: f"quellbrook-contract-{target}:test" for target in ("etl", "toolbox", "chat")}
    for target, image in images.items():
        assert _docker("build", "--target", target, "-t", image, str(ROOT)).returncode == 0, target

    etl = _docker(
        "run",
        "--rm",
        *hardened,
        "-e",
        "DATA_DIR=/app/data",
        "-e",
        "STORAGE_DIR=/app/.storage",
        "-v",
        f"{ROOT / 'data'}:/app/data:ro",
        "-v",
        f"{storage['medallion']}:/app/.storage/medallion",
        images["etl"],
    )
    assert etl.returncode == 0, etl.stderr[-2000:]
    assert (storage["medallion"] / "gold" / "customer_360.parquet").is_file()

    # Split mode exactly as docker-compose runs it: chat reaches the toolbox over a private network.
    network = f"quellbrook-contract-net-{os.getpid()}"
    assert _docker("network", "create", network).returncode == 0
    names: list[str] = []
    try:
        for target, port, own, extra in (
            ("toolbox", 8001, "oltp", []),
            ("chat", 8000, "copilot", ["-e", "ALTPAY_BASE_URL=http://toolbox:8001"]),
        ):
            name = f"quellbrook-contract-ro-{target}-{os.getpid()}"
            names.append(name)
            started = _docker(
                "run",
                "-d",
                "--name",
                name,
                "--network",
                network,
                "--network-alias",
                target,
                *hardened,
                "-e",
                "ALTPAY_INTERNAL_TOKEN=contract-test-token",
                "-e",
                "STORAGE_DIR=/app/.storage",
                *extra,
                "-v",
                f"{storage['medallion']}:/app/.storage/medallion:ro",
                "-v",
                f"{storage[own]}:/app/.storage/{own}",
                images[target],
            )
            assert started.returncode == 0, started.stderr
            probe = "import urllib.request; print(urllib.request.urlopen('http://127.0.0.1:%d/health').status)" % port
            healthy = None
            for _ in range(60):
                healthy = _docker("exec", name, "/app/.venv/bin/python", "-c", probe, timeout=30)
                if healthy.returncode == 0:
                    break
                time.sleep(1)
            assert healthy is not None and healthy.returncode == 0 and healthy.stdout.strip() == "200", (
                target,
                _docker("logs", name).stderr[-2000:],
            )
            user = _docker("exec", name, "id", "-u")
            assert user.stdout.strip() == "1000", (target, user.stdout)
    finally:
        for name in names:
            _docker("rm", "-f", name)
        _docker("network", "rm", network)
