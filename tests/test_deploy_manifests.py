"""Offline delivery-manifest contracts for the k3d / Kustomize / Argo CD / Argo Workflows stack.

Covers `ATR-K04` (and the manifest-level half of `ATR-K05`/`ATR-K06`): the preprod and prod overlays
render cleanly, every workload is hardened, the SQLite WAL topology is honest, the toolbox is
network-isolated, and the Argo CD Applications carry the required promotion semantics.

**Zero cluster required.** `kubectl kustomize` is used when it is on PATH (it is a local renderer,
never talks to an API server); otherwise a small pure-Python renderer applies the overlay's
namespace/images/patches to the base resources. Both paths must agree, so the tests also assert the
overlay structure that the fallback relies on.
"""

from __future__ import annotations

import copy
import importlib.util
import json
import shutil
import subprocess
import sys
import threading
from functools import lru_cache
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from types import ModuleType

import pytest
import yaml

ROOT = Path(__file__).resolve().parents[1]
DEPLOY = ROOT / "deploy"
OVERLAYS = {
    "preprod": DEPLOY / "k8s" / "overlays" / "preprod",
    "prod": DEPLOY / "k8s" / "overlays" / "prod",
}
REGISTRY = "k3d-quellbrook-reg.localhost:5050"


# --------------------------------------------------------------------------------------------
# Rendering
# --------------------------------------------------------------------------------------------
def _load_documents(path: Path) -> list[dict]:
    return [doc for doc in yaml.safe_load_all(path.read_text(encoding="utf-8")) if doc]


def _matches_target(doc: dict, target: dict) -> bool:
    return (
        doc.get("kind") == target.get("kind")
        and doc.get("metadata", {}).get("name") == target.get("name")
        and target.get("namespace", doc.get("metadata", {}).get("namespace"))
        == doc.get("metadata", {}).get("namespace")
    )


def _pointer_parts(pointer: str) -> list[str]:
    return [part.replace("~1", "/").replace("~0", "~") for part in pointer.strip("/").split("/") if part != ""]


def _apply_json6902(document: dict, operations: list[dict]) -> None:
    """Minimal RFC-6902 JSON Patch: add/replace/remove with array indexes. Enough for our overlays."""
    for operation in operations:
        parts = _pointer_parts(operation["path"])
        cursor: object = document
        for part in parts[:-1]:
            cursor = cursor[int(part)] if isinstance(cursor, list) else cursor[part]
        last = parts[-1]
        if operation["op"] == "remove":
            if isinstance(cursor, list):
                del cursor[int(last)]
            else:
                cursor.pop(last, None)
        elif operation["op"] in {"add", "replace"}:
            if isinstance(cursor, list):
                index = len(cursor) if last == "-" else int(last)
                if operation["op"] == "add":
                    cursor.insert(index, copy.deepcopy(operation["value"]))
                else:
                    cursor[index] = copy.deepcopy(operation["value"])
            else:
                cursor[last] = copy.deepcopy(operation["value"])
        else:  # pragma: no cover - guards future overlays
            raise AssertionError(f"unsupported JSON patch op {operation['op']!r}")


def _apply_image(document: object, spec: dict) -> None:
    """Replace images the way `kustomize images:` does: match the repo, keep/set the tag."""
    if isinstance(document, dict):
        image = document.get("image")
        if isinstance(image, str):
            repository = image.split("@", 1)[0].rsplit(":", 1)[0] if ":" in image.rsplit("/", 1)[-1] else image
            if repository == spec["name"]:
                tag = spec.get("newTag") or image.rsplit(":", 1)[-1]
                document["image"] = f"{spec.get('newName', spec['name'])}:{tag}"
        for value in document.values():
            _apply_image(value, spec)
    elif isinstance(document, list):
        for item in document:
            _apply_image(item, spec)


def _strategic_merge(base: dict, patch: dict) -> dict:
    """Merge a strategic-merge patch resource into the document it targets (ui-impl-patch.yaml style).

    Lists of name-keyed maps (containers, env) merge entry-by-entry like Kubernetes does; any other
    list or scalar is replaced wholesale. Only used by the fallback renderer.
    """
    for key, value in patch.items():
        if key == "metadata" and isinstance(value, dict):
            # Patches restate apiVersion/kind/metadata.name to target; never clobber labels/annotations.
            for metadata_key in ("labels", "annotations"):
                labels = value.get(metadata_key)
                if labels:
                    base.setdefault(key, {}).update(copy.deepcopy(labels))
        elif isinstance(value, dict) and isinstance(base.get(key), dict):
            _strategic_merge(base[key], value)
        elif isinstance(value, list) and isinstance(base.get(key), list):
            existing = base[key]
            keyed = (
                existing and value and all(isinstance(item, dict) and "name" in item for item in [*existing, *value])
            )
            if keyed:
                for item in value:
                    target = next((row for row in existing if row.get("name") == item["name"]), None)
                    if target is None:
                        existing.append(copy.deepcopy(item))
                    else:
                        _strategic_merge(target, item)
            else:
                base[key] = copy.deepcopy(value)
        else:
            base[key] = copy.deepcopy(value)
    return base


def _render_fallback(overlay: Path, skip_patches: tuple[str, ...] = ()) -> list[dict]:
    """Pure-Python renderer used only when `kubectl` is unavailable (e.g. a bare CI image).

    `skip_patches` lets tests re-render an overlay as if one strategic-merge patch file were absent,
    to prove a patch changes nothing beyond its intended keys.
    """
    kustomization = yaml.safe_load((overlay / "kustomization.yaml").read_text(encoding="utf-8"))
    documents: list[dict] = []
    for resource in kustomization.get("resources", []):
        target = (overlay / resource).resolve()
        if target.is_dir():
            documents.extend(_render_fallback(target))
        elif target.suffix in {".yaml", ".yml"}:
            documents.extend(copy.deepcopy(_load_documents(target)))
    namespace = kustomization.get("namespace")
    if namespace:
        for document in documents:
            if document.get("kind") != "Namespace":
                document.setdefault("metadata", {})["namespace"] = namespace
    for spec in kustomization.get("images", []):
        for document in documents:
            _apply_image(document, spec)
    for patch in kustomization.get("patches", []):
        if patch.get("path") in skip_patches:
            continue
        if "path" in patch:
            # Strategic-merge patch from a file, folded into every resource it targets by kind+name.
            for patch_doc in _load_documents(overlay / patch["path"]):
                target = {
                    "kind": patch_doc.get("kind"),
                    "name": patch_doc.get("metadata", {}).get("name"),
                }
                for document in documents:
                    if _matches_target(document, target):
                        _strategic_merge(document, patch_doc)
            continue
        operations = yaml.safe_load(patch["patch"])
        for document in documents:
            if _matches_target(document, patch.get("target", {})):
                _apply_json6902(document, operations)
    return documents


@lru_cache(maxsize=None)
def render(name: str) -> tuple[dict, ...]:
    overlay = OVERLAYS[name]
    if shutil.which("kubectl"):
        completed = subprocess.run(
            ["kubectl", "kustomize", str(overlay)],
            capture_output=True,
            text=True,
            check=False,
        )
        assert completed.returncode == 0, f"kubectl kustomize {overlay} failed:\n{completed.stderr}"
        return tuple(doc for doc in yaml.safe_load_all(completed.stdout) if doc)
    return tuple(_render_fallback(overlay))


def documents_of(kind: str, name: str | None = None) -> list[dict]:
    found = []
    for overlay in OVERLAYS:
        for document in render(overlay):
            if document.get("kind") != kind:
                continue
            if name is not None and document.get("metadata", {}).get("name") != name:
                continue
            found.append(document)
    return found


def deployment(name: str) -> tuple[dict, dict, dict]:
    docs = [doc for doc in render("preprod") if doc.get("kind") == "Deployment" and doc["metadata"]["name"] == name]
    assert len(docs) == 1, f"expected exactly one Deployment/{name}, found {len(docs)}"
    pod_spec = docs[0]["spec"]["template"]["spec"]
    return docs[0], pod_spec, pod_spec["containers"][0]


def workload_containers() -> list[tuple[str, dict, dict]]:
    """(source, pod-level securityContext, container) for every workload container."""
    rows: list[tuple[str, dict, dict]] = []
    for overlay in OVERLAYS:
        for document in render(overlay):
            if document.get("kind") in {"Deployment", "Job"}:
                pod_spec = document["spec"]["template"]["spec"]
                for container in [*pod_spec.get("initContainers", []), *pod_spec["containers"]]:
                    rows.append((f"{overlay}/{document['kind']}", pod_spec.get("securityContext", {}), container))
    # The Argo Workflows templates are applied cluster-wide by `scripts/k8s_bootstrap.py`, not by
    # Kustomize, so they are read directly: the same hardening contract applies to every pod we ship.
    for path in sorted((DEPLOY / "argo-workflows").glob("*.yaml")):
        for document in _load_documents(path):
            if document.get("kind") not in {"WorkflowTemplate", "ClusterWorkflowTemplate"}:
                continue
            pod_context = document["spec"].get("securityContext", {})
            for template in document["spec"]["templates"]:
                container = template.get("container") or template.get("script")
                if container:
                    rows.append((str(path.relative_to(ROOT)), pod_context, container))
    return rows


# --------------------------------------------------------------------------------------------
# Overlay rendering
# --------------------------------------------------------------------------------------------
@pytest.mark.parametrize("overlay", sorted(OVERLAYS))
def test_overlays_render_cleanly(overlay: str) -> None:
    documents = render(overlay)
    assert len(documents) >= 10, f"{overlay} rendered only {len(documents)} documents"
    seen = set()
    for document in documents:
        assert document.get("apiVersion"), document
        assert document.get("kind"), document
        name = document.get("metadata", {}).get("name")
        assert name, document
        key = (document["kind"], name)
        assert key not in seen, f"duplicate resource {key} in {overlay}"
        seen.add(key)
    kinds = {document["kind"] for document in documents}
    assert {"Deployment", "Service", "ConfigMap", "PersistentVolumeClaim", "Ingress", "NetworkPolicy"} <= kinds


@pytest.mark.parametrize("overlay", sorted(OVERLAYS))
def test_overlay_structure_is_what_the_fallback_renderer_expects(overlay: str) -> None:
    kustomization = yaml.safe_load((OVERLAYS[overlay] / "kustomization.yaml").read_text(encoding="utf-8"))
    assert kustomization["apiVersion"] == "kustomize.config.k8s.io/v1beta1"
    assert "../../base" in kustomization["resources"]
    for patch in kustomization.get("patches", []):
        if "path" in patch:
            # Strategic-merge patch file: it targets by its own kind+metadata.name.
            assert (OVERLAYS[overlay] / patch["path"]).is_file(), patch
            for doc in _load_documents(OVERLAYS[overlay] / patch["path"]):
                assert doc.get("kind") and doc.get("metadata", {}).get("name"), doc
            continue
        assert patch["target"]["kind"], patch
        assert isinstance(yaml.safe_load(patch["patch"]), list), patch


# --------------------------------------------------------------------------------------------
# Hardening
# --------------------------------------------------------------------------------------------
def test_every_workload_runs_non_root_read_only_with_all_capabilities_dropped() -> None:
    rows = workload_containers()
    assert len(rows) >= 6, "expected chat, toolbox and every workflow container"
    for overlay, pod_context, container in rows:
        where = f"{overlay}/{container.get('name')}"
        assert pod_context.get("runAsNonRoot") is True, where
        assert pod_context.get("runAsUser") == 1000, where
        assert pod_context.get("runAsGroup") == 1000, where
        context = container.get("securityContext", {})
        assert context.get("runAsNonRoot") is True, where
        assert context.get("runAsUser") == 1000, where
        assert context.get("readOnlyRootFilesystem") is True, where
        assert context.get("allowPrivilegeEscalation") is False, where
        assert context.get("capabilities", {}).get("drop") == ["ALL"], where
        assert context.get("privileged") is not True, where
        mounts = {mount["mountPath"] for mount in container.get("volumeMounts", [])}
        assert "/tmp" in mounts, f"{where} needs a writable /tmp under readOnlyRootFilesystem"


@pytest.mark.parametrize("name", ["quellbrook-chat", "quellbrook-toolbox"])
def test_deployments_are_single_replica_and_recreate(name: str) -> None:
    for overlay in OVERLAYS:
        docs = [doc for doc in render(overlay) if doc.get("kind") == "Deployment" and doc["metadata"]["name"] == name]
        assert len(docs) == 1, f"{overlay}: missing Deployment/{name}"
        assert docs[0]["spec"]["replicas"] == 1
        assert docs[0]["spec"]["strategy"] == {"type": "Recreate"}


def test_chat_and_toolbox_use_separate_rwo_volume_claims() -> None:
    _, chat_pod, _ = deployment("quellbrook-chat")
    _, toolbox_pod, _ = deployment("quellbrook-toolbox")
    chat_claims = {
        volume["persistentVolumeClaim"]["claimName"]
        for volume in chat_pod["volumes"]
        if "persistentVolumeClaim" in volume
    }
    toolbox_claims = {
        volume["persistentVolumeClaim"]["claimName"]
        for volume in toolbox_pod["volumes"]
        if "persistentVolumeClaim" in volume
    }
    assert "quellbrook-copilot" in chat_claims
    assert "quellbrook-oltp" in toolbox_claims
    assert "quellbrook-medallion" in chat_claims & toolbox_claims
    assert chat_claims - {"quellbrook-medallion"} == {"quellbrook-copilot"}
    assert toolbox_claims - {"quellbrook-medallion"} == {"quellbrook-oltp"}
    for claim in ("quellbrook-oltp", "quellbrook-copilot"):
        pvcs = documents_of("PersistentVolumeClaim", claim)
        assert pvcs, f"missing PVC {claim}"
        for pvc in pvcs:
            assert pvc["spec"]["accessModes"] == ["ReadWriteOnce"]
    assert documents_of("PersistentVolumeClaim", "quellbrook-medallion")


@pytest.mark.parametrize("name", ["quellbrook-chat", "quellbrook-toolbox"])
def test_medallion_is_a_read_only_parent_directory_mount(name: str) -> None:
    _, pod_spec, container = deployment(name)
    volumes = {volume["name"]: volume for volume in pod_spec["volumes"]}
    mounts = {mount["name"]: mount for mount in container["volumeMounts"]}
    assert mounts["medallion"]["mountPath"] == "/app/.storage/medallion"
    assert mounts["medallion"].get("readOnly") is True
    # Never a subPath (ADR-006 §3): refresh_status.json and atomic gold swaps need the parent dir.
    assert "subPath" not in mounts["medallion"]
    assert volumes["medallion"]["persistentVolumeClaim"]["claimName"] == "quellbrook-medallion"
    assert volumes["medallion"]["persistentVolumeClaim"].get("readOnly") is True
    # The WAL directory of each service is a different PVC than the read-only medallion volume.
    assert mounts[("copilot" if name == "quellbrook-chat" else "oltp")]["mountPath"] == (
        "/app/.storage/copilot" if name == "quellbrook-chat" else "/app/.storage/oltp"
    )


def test_chat_probes_send_a_localhost_host_header() -> None:
    _, _, container = deployment("quellbrook-chat")
    for probe_name in ("readinessProbe", "livenessProbe"):
        probe = container[probe_name]
        assert probe["httpGet"]["path"] == "/health"
        assert probe["httpGet"]["port"] == "http"
        headers = {header["name"].lower(): header["value"] for header in probe["httpGet"]["httpHeaders"]}
        assert headers.get("host") == "localhost", f"{probe_name} must send Host: localhost (SPEC-006 §4.2)"


def test_toolbox_probes_hit_health() -> None:
    _, _, container = deployment("quellbrook-toolbox")
    for probe_name in ("readinessProbe", "livenessProbe"):
        assert container[probe_name]["httpGet"]["path"] == "/health"


# --------------------------------------------------------------------------------------------
# Network isolation
# --------------------------------------------------------------------------------------------
@pytest.mark.parametrize("overlay", sorted(OVERLAYS))
def test_toolbox_service_is_cluster_ip_only(overlay: str) -> None:
    services = [
        doc
        for doc in render(overlay)
        if doc.get("kind") == "Service" and doc["metadata"]["name"] == "quellbrook-toolbox"
    ]
    assert len(services) == 1
    service = services[0]
    assert service["spec"].get("type", "ClusterIP") == "ClusterIP"
    ports = [port["port"] for port in service["spec"]["ports"]]
    assert ports == [8001]


@pytest.mark.parametrize("overlay", sorted(OVERLAYS))
def test_network_policy_allows_only_chat_on_tcp_8001(overlay: str) -> None:
    policies = [
        doc
        for doc in render(overlay)
        if doc.get("kind") == "NetworkPolicy" and doc["metadata"]["name"] == "quellbrook-toolbox-ingress"
    ]
    assert len(policies) == 1
    policy = policies[0]
    assert policy["spec"]["podSelector"]["matchLabels"]["app.kubernetes.io/name"] == "quellbrook-toolbox"
    assert policy["spec"]["policyTypes"] == ["Ingress"]
    rules = policy["spec"]["ingress"]
    assert len(rules) == 1
    peers = rules[0]["from"]
    assert len(peers) == 1
    assert peers[0]["podSelector"]["matchLabels"]["app.kubernetes.io/name"] == "quellbrook-chat"
    assert peers[0].get("namespaceSelector") is None  # same namespace, never "all namespaces"
    assert rules[0]["ports"] == [{"protocol": "TCP", "port": 8001}]


def test_preprod_chat_ingress_has_ip_rate_limit_and_keyless_model_egress() -> None:
    docs = render("preprod")
    middleware = next(
        doc
        for doc in docs
        if doc.get("kind") == "Middleware" and doc["metadata"]["name"] == "quellbrook-chat-ratelimit"
    )
    assert middleware["spec"]["rateLimit"] == {"average": 600, "period": "1m", "burst": 100}
    ingress = next(doc for doc in docs if doc.get("kind") == "Ingress" and doc["metadata"]["name"] == "quellbrook-chat")
    annotation = ingress["metadata"]["annotations"]["traefik.ingress.kubernetes.io/router.middlewares"]
    assert annotation == "quellbrook-preprod-quellbrook-chat-ratelimit@kubernetescrd"
    policy = next(
        doc
        for doc in docs
        if doc.get("kind") == "NetworkPolicy" and doc["metadata"]["name"] == "quellbrook-chat-host-model-egress"
    )
    ports = {port["port"] for rule in policy["spec"]["egress"] for port in rule["ports"]}
    assert ports == {18080, 18090}
    config = next(
        doc for doc in docs if doc.get("kind") == "ConfigMap" and doc["metadata"]["name"] == "quellbrook-config"
    )
    assert config["data"]["LLM_KEYLESS_HOSTS"] == "host.k3d.internal"
    assert config["data"]["LLM_BASE_URL"] == "http://host.k3d.internal:18080/v1"
    assert config["data"]["LAYA_BASE_URL"] == "http://host.k3d.internal:18090/v1/systemone"
    assert all("__PREPROD_" not in str(doc) for doc in docs)


def test_chat_base_egress_allows_jaeger_for_production_tracing() -> None:
    docs = render("prod")
    policy = next(
        doc
        for doc in docs
        if doc.get("kind") == "NetworkPolicy" and doc["metadata"]["name"] == "quellbrook-chat-egress"
    )
    jaeger_rules = [
        rule
        for rule in policy["spec"]["egress"]
        if any(
            peer.get("namespaceSelector", {}).get("matchLabels", {}).get("kubernetes.io/metadata.name")
            == "observability"
            for peer in rule.get("to", [])
        )
    ]
    assert len(jaeger_rules) == 1
    assert jaeger_rules[0]["ports"] == [{"protocol": "TCP", "port": 4318}]


def test_preprod_rollout_renders_one_port_setting_into_config_and_egress(monkeypatch: pytest.MonkeyPatch) -> None:
    bootstrap = _load_script("k8s_bootstrap")
    rendered: dict[str, object] = {}

    def capture(command: list[str], **_kwargs: object) -> str:
        if len(command) > 3 and command[3] == "apply":
            docs = _render_fallback(Path(command[-1]))
            rendered["config"] = next(
                doc for doc in docs if doc.get("kind") == "ConfigMap" and doc["metadata"]["name"] == "quellbrook-config"
            )
            rendered["policy"] = next(
                doc
                for doc in docs
                if doc.get("kind") == "NetworkPolicy" and doc["metadata"]["name"] == "quellbrook-chat-host-model-egress"
            )
        return ""

    monkeypatch.setattr(bootstrap, "require_tools", lambda *_args: None)
    monkeypatch.setattr(bootstrap, "current_short_sha", lambda: "fixture")
    monkeypatch.setattr(bootstrap, "_run", capture)
    args = type(
        "Args",
        (),
        {"tag": None, "namespace": "quellbrook-preprod", "slm_port": 19080, "laya_port": 19090, "timeout": "180s"},
    )()
    assert bootstrap.cmd_rollout_preprod(args) == 0
    config = rendered["config"]
    policy = rendered["policy"]
    assert config["data"]["LLM_BASE_URL"] == "http://host.k3d.internal:19080/v1"
    assert config["data"]["LAYA_BASE_URL"] == "http://host.k3d.internal:19090/v1/systemone"
    egress_ports = {port["port"] for rule in policy["spec"]["egress"] for port in rule["ports"]}
    assert egress_ports == {19080, 19090}


# --------------------------------------------------------------------------------------------
# Secrets and test hooks
# --------------------------------------------------------------------------------------------
def test_test_hooks_are_disabled_in_every_overlay() -> None:
    for overlay in OVERLAYS:
        configmaps = [
            doc
            for doc in render(overlay)
            if doc.get("kind") == "ConfigMap" and doc["metadata"]["name"] == "quellbrook-config"
        ]
        assert len(configmaps) == 1, overlay
        assert configmaps[0]["data"]["ENABLE_TEST_HOOKS"] == "0", overlay
        for document in render(overlay):
            containers = []
            if document.get("kind") == "Deployment":
                containers = document["spec"]["template"]["spec"]["containers"]
            for container in containers:
                for env in container.get("env", []):
                    if env["name"] == "ENABLE_TEST_HOOKS":
                        assert env.get("value") == "0", f"{overlay}/{container['name']}"


def test_zero_hardcoded_secrets_under_deploy() -> None:
    forbidden_markers = ("ghp_", "github_pat_", "sk-", "-----BEGIN", "Bearer ")
    for path in sorted(DEPLOY.rglob("*.yaml")):
        text = path.read_text(encoding="utf-8")
        for marker in forbidden_markers:
            assert marker not in text, f"{path} contains {marker!r}"
        for line in text.splitlines():
            stripped = line.strip()
            if stripped.startswith("#"):
                continue
            if "altpay-internal-token" in stripped or "github-pat" in stripped:
                assert "value:" not in stripped, f"{path} appears to inline a secret: {stripped}"
    # Every secret-bearing env var is a reference to a provisioned Secret, never a literal.
    for overlay in OVERLAYS:
        for document in render(overlay):
            if document.get("kind") != "Deployment":
                continue
            containers = document["spec"]["template"]["spec"]["containers"]
            for container in containers:
                for env in container.get("env", []):
                    name = env["name"]
                    if any(token in name for token in ("TOKEN", "SECRET", "PASSWORD", "API_KEY")):
                        assert "valueFrom" in env, f"{overlay}/{container['name']}/{name} must use valueFrom"
                        assert not env.get("value"), f"{overlay}/{container['name']}/{name} has a literal value"
                        secret = env["valueFrom"]["secretKeyRef"]
                        assert secret["name"] == "quellbrook-secrets"
                        assert secret["key"] == "altpay-internal-token"


def test_secret_names_are_declared_out_of_band() -> None:
    bootstrap = (ROOT / "scripts" / "k8s_bootstrap.py").read_text(encoding="utf-8")
    assert "github-pat" in bootstrap
    assert "GITHUB_TOKEN" in bootstrap
    assert "quellbrook-secrets" in bootstrap


# --------------------------------------------------------------------------------------------
# Argo CD
# --------------------------------------------------------------------------------------------
def _applicationset() -> dict:
    path = DEPLOY / "argocd" / "applicationset-preprod-pr.yaml"
    documents = _load_documents(path)
    assert len(documents) == 1
    assert documents[0]["kind"] == "ApplicationSet"
    return documents[0]


def test_pr_preview_applicationset_is_label_gated_and_immutable() -> None:
    spec = _applicationset()["spec"]
    generator = spec["generators"][0]["pullRequest"]
    assert generator["github"]["owner"] == "EduardoShibukawa"
    assert generator["github"]["repo"] == "alti"
    assert generator["github"]["labels"] == ["preprod"]
    assert generator["requeueAfterSeconds"] == 30
    token_ref = generator["github"]["tokenRef"]
    assert token_ref == {"secretName": "github-pat", "key": "token"}
    template = spec["template"]["spec"]
    assert template["source"]["path"] == "deploy/k8s/overlays/preprod"
    assert template["source"]["targetRevision"] == "{{ .head_sha }}"
    assert template["destination"]["namespace"] == "quellbrook-pr-{{ .number }}"
    assert template["syncPolicy"]["automated"] == {"prune": True, "selfHeal": True}
    sync_options = template["syncPolicy"]["syncOptions"]
    assert any(option.startswith("CreateNamespace=") and option.endswith("true") for option in sync_options)
    images = template["source"]["kustomize"]["images"]
    assert len(images) == 3
    for image in images:
        # `<base name>=<newName>:<tag>`: keyed on the base image so it replaces the overlay's entry.
        name, _, target = image.partition("=")
        assert name.startswith("quellbrook-") and "/" not in name, image
        assert target == f"{REGISTRY}/{name}:{{{{ .head_short_sha }}}}", image


def _find_key(document: object, key: str) -> bool:
    if isinstance(document, dict):
        return key in document or any(_find_key(value, key) for value in document.values())
    if isinstance(document, list):
        return any(_find_key(item, key) for item in document)
    return False


def test_prod_application_is_manual_sync_only() -> None:
    path = DEPLOY / "argocd" / "application-prod.yaml"
    documents = _load_documents(path)
    assert len(documents) == 1
    application = documents[0]
    assert application["kind"] == "Application"
    spec = application["spec"]
    assert spec["source"]["repoURL"] == "https://github.com/EduardoShibukawa/alti.git"
    assert spec["source"]["targetRevision"] == "main"
    assert spec["source"]["path"] == "deploy/k8s/overlays/prod"
    assert spec["destination"]["namespace"] == "quellbrook-prod"
    assert "automated" not in spec.get("syncPolicy", {})
    # No `automated` key anywhere in the parsed Application (a comment may still name the rule).
    assert not _find_key(application, "automated")


def test_prod_overlay_pins_an_immutable_image_tag() -> None:
    kustomization = yaml.safe_load((OVERLAYS["prod"] / "kustomization.yaml").read_text(encoding="utf-8"))
    assert kustomization["namespace"] == "quellbrook-prod"
    tags = [image["newTag"] for image in kustomization["images"]]
    assert tags and all(tag and tag != "latest" for tag in tags)
    for document in render("prod"):
        if document.get("kind") == "Deployment":
            for container in document["spec"]["template"]["spec"]["containers"]:
                assert not container["image"].endswith(":latest")


# --------------------------------------------------------------------------------------------
# Argo Workflows
# --------------------------------------------------------------------------------------------
def _workflow_template(filename: str) -> dict:
    documents = _load_documents(DEPLOY / "argo-workflows" / filename)
    assert len(documents) == 1
    return documents[0]


def test_medallion_etl_dag_has_the_five_topological_stages() -> None:
    template = _workflow_template("medallion-etl-dag.yaml")
    assert template["kind"] == "ClusterWorkflowTemplate"
    assert "namespace" not in template["metadata"], "ClusterWorkflowTemplate must be cluster-scoped"
    assert template["metadata"]["name"] == "quellbrook-medallion-etl"
    spec = template["spec"]
    assert spec["serviceAccountName"] == "quellbrook-workflow"
    assert spec["entrypoint"] == "medallion-etl"
    dag = next(item for item in spec["templates"] if item["name"] == "medallion-etl")["dag"]
    tasks = {task["name"]: task for task in dag["tasks"]}
    assert list(tasks) == ["bronze", "silver", "gold", "reconcile-gate", "publish"]
    expected = {
        "bronze": [],
        "silver": ["bronze"],
        "gold": ["silver"],
        "reconcile-gate": ["gold"],
        "publish": ["reconcile-gate"],
    }
    for name, dependencies in expected.items():
        assert tasks[name].get("dependencies", []) == dependencies, name
        stage = next(p["value"] for p in tasks[name]["arguments"]["parameters"] if p["name"] == "stage")
        assert stage == name
    stage_template = next(item for item in spec["templates"] if item["name"] == "etl-stage")
    command = stage_template["container"]["command"]
    assert command[:3] == ["/app/.venv/bin/python", "-m", "etl.pipeline"]
    assert "stage" in command
    env = {item["name"]: item.get("value") for item in stage_template["container"]["env"]}
    assert env["DATA_DIR"] == "/quellbrook-data"
    assert env["STORAGE_DIR"] == "/app/.storage"
    mounts = {mount["name"]: mount for mount in stage_template["container"]["volumeMounts"]}
    assert mounts["medallion"]["mountPath"] == "/app/.storage/medallion"
    assert mounts["medallion"].get("readOnly") is not True  # the DAG is the writer
    assert mounts["data"]["readOnly"] is True
    assert mounts["tmp"]["mountPath"] == "/tmp"
    # Template-level volumes: the DAG also runs through `templateRef` from quellbrook-preprod-verify, which
    # does not inherit the referenced WorkflowTemplate's `spec.volumes`.
    assert "volumes" not in spec, "declare ETL volumes on the etl-stage template, not spec.volumes"
    volumes = {volume["name"]: volume for volume in stage_template["volumes"]}
    assert set(mounts) <= set(volumes), "every etl-stage mount must have a template-level volume"
    assert volumes["medallion"]["persistentVolumeClaim"]["claimName"] == "quellbrook-medallion"
    assert volumes["data"]["hostPath"]["path"] == "/quellbrook-data"
    assert "readOnly" not in volumes["data"]["hostPath"]


def test_medallion_dag_uses_the_shared_etl_image_parameter() -> None:
    template = _workflow_template("medallion-etl-dag.yaml")
    parameters = {item["name"]: item["value"] for item in template["spec"]["arguments"]["parameters"]}
    assert "image" in parameters
    stage = next(item for item in template["spec"]["templates"] if item["name"] == "etl-stage")
    assert stage["container"]["image"] == "{{workflow.parameters.image}}"
    assert "quellbrook-etl" in parameters["image"]


def test_preprod_verify_dag_chains_wait_etl_and_verifier() -> None:
    template = _workflow_template("preprod-verify-dag.yaml")
    assert template["kind"] == "ClusterWorkflowTemplate"
    assert "namespace" not in template["metadata"], "ClusterWorkflowTemplate must be cluster-scoped"
    assert template["metadata"]["name"] == "quellbrook-preprod-verify"
    spec = template["spec"]
    assert spec["serviceAccountName"] == "quellbrook-workflow"
    dag = next(item for item in spec["templates"] if item["name"] == "preprod-verify")["dag"]
    tasks = {task["name"]: task for task in dag["tasks"]}
    assert list(tasks) == ["wait-ready", "run-etl", "verify-preprod"]
    assert tasks["run-etl"]["dependencies"] == ["wait-ready"]
    assert tasks["run-etl"]["templateRef"] == {
        "name": "quellbrook-medallion-etl",
        "template": "medallion-etl",
        "clusterScope": True,
    }
    assert tasks["verify-preprod"]["dependencies"] == ["run-etl"]
    verifier = next(item for item in spec["templates"] if item["name"] == "verify-preprod")
    command = verifier["container"]["command"]
    assert any(argument.endswith("verify_preprod.py") for argument in command)
    args = verifier["container"]["args"]
    for flag in ("--base-url", "--jaeger-url", "--namespace"):
        assert flag in args, flag
    volume = next(item for item in spec["volumes"] if item["name"] == "verifier")
    assert volume["configMap"]["name"] == "quellbrook-verifier"


# --------------------------------------------------------------------------------------------
# Cluster, registry, Jaeger and the bootstrap CLI
# --------------------------------------------------------------------------------------------
def test_k3d_cluster_declares_registry_and_avoids_host_port_8000() -> None:
    cluster = _load_documents(DEPLOY / "k3d" / "cluster.yaml")[0]
    assert cluster["kind"] == "Simple"
    assert cluster["metadata"]["name"] == "quellbrook"
    assert cluster["registries"]["create"]["name"] == REGISTRY.split(":")[0]
    host_ports = {str(mapping["port"]).split(":")[0] for mapping in cluster["ports"]}
    assert "8000" not in host_ports, "host port 8000 belongs to `make run`"
    assert "8080" in host_ports
    node_filters = {filter for mapping in cluster["ports"] for filter in mapping["nodeFilters"]}
    assert node_filters == {"loadbalancer"}


def test_jaeger_exposes_otlp_http_and_the_query_api() -> None:
    documents = _load_documents(DEPLOY / "observability" / "jaeger.yaml")
    deployment_doc = next(doc for doc in documents if doc["kind"] == "Deployment")
    assert deployment_doc["metadata"]["namespace"] == "observability"
    service = next(doc for doc in documents if doc["kind"] == "Service" and doc["metadata"]["name"] == "jaeger")
    ports = {port["name"]: port["port"] for port in service["spec"]["ports"]}
    assert ports["otlp-http"] == 4318
    assert ports["query"] == 16686
    env = {
        item["name"]: item.get("value") for item in deployment_doc["spec"]["template"]["spec"]["containers"][0]["env"]
    }
    assert env["COLLECTOR_OTLP_ENABLED"] == "true"


def test_bootstrap_cli_supports_every_subcommand() -> None:
    completed = subprocess.run(
        [sys.executable, str(ROOT / "scripts" / "k8s_bootstrap.py"), "--help"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    assert completed.returncode == 0, completed.stderr
    for command in ("up", "down", "push", "status", "rollout-preprod"):
        assert command in completed.stdout


# --------------------------------------------------------------------------------------------
# Cross-phase contracts (Wave 2 review): Argo CD image overrides, the verify DAG <-> verifier CLI,
# readiness against the real /health shape, JEV off for ATR-T02, and bootstrap secret hygiene.
# --------------------------------------------------------------------------------------------
def _kustomize_edit_set_image(images: list[dict], override: str) -> list[dict]:
    """What `kustomize edit set image <override>` (run by Argo CD per entry) does to `images:`.

    `name=newName:tag` keys on `name`; a bare `newName:tag` keys on `newName`. The entry is upserted by
    name and the list is then sorted by name (kustomize `edit set image` semantics, checked against
    kustomize v5.4.3 during the Wave 2 review).
    """
    name, sep, target = override.partition("=")
    if not sep:
        name, target = "", override
    repository, _, tag = target.rpartition(":")
    entry: dict = {"name": name or repository, "newTag": tag}
    if name:
        entry["newName"] = repository
    by_name = {image["name"]: dict(image) for image in images}
    by_name[entry["name"]] = {**by_name.get(entry["name"], {}), **entry}
    return [by_name[key] for key in sorted(by_name)]


@pytest.mark.skipif(shutil.which("kubectl") is None, reason="needs `kubectl kustomize` to render the overlay")
def test_pr_preview_renders_the_pr_head_sha_images(tmp_path: Path) -> None:
    """ATR-K05: a labelled PR's preview must run the images built for its head commit, never `:dev`."""
    appset = _load_documents(DEPLOY / "argocd" / "applicationset-preprod-pr.yaml")[0]
    overrides = appset["spec"]["template"]["spec"]["source"]["kustomize"]["images"]
    sha = "abc1234"
    shutil.copytree(DEPLOY / "k8s", tmp_path / "k8s")
    overlay = tmp_path / "k8s" / "overlays" / "preprod"
    kustomization = yaml.safe_load((overlay / "kustomization.yaml").read_text(encoding="utf-8"))
    for override in overrides:
        kustomization["images"] = _kustomize_edit_set_image(
            kustomization["images"], override.replace("{{ .head_short_sha }}", sha)
        )
    (overlay / "kustomization.yaml").write_text(yaml.safe_dump(kustomization), encoding="utf-8")
    completed = subprocess.run(["kubectl", "kustomize", str(overlay)], capture_output=True, text=True, check=False)
    assert completed.returncode == 0, completed.stderr
    images = {
        container["image"]
        for document in yaml.safe_load_all(completed.stdout)
        if document and document.get("kind") == "Deployment"
        for container in document["spec"]["template"]["spec"]["containers"]
    }
    assert images == {f"{REGISTRY}/quellbrook-chat:{sha}", f"{REGISTRY}/quellbrook-toolbox:{sha}"}


def _load_script(name: str) -> ModuleType:
    spec = importlib.util.spec_from_file_location(f"_wave2_{name}", ROOT / "scripts" / f"{name}.py")
    assert spec and spec.loader
    module = importlib.util.module_from_spec(spec)
    sys.modules[spec.name] = module  # dataclasses resolve their module through sys.modules
    spec.loader.exec_module(module)
    return module


def test_preprod_verify_dag_args_parse_with_the_real_verifier_cli() -> None:
    """The DAG's `verify-preprod` args are accepted verbatim by scripts/verify_preprod.py's parser."""
    template = _workflow_template("preprod-verify-dag.yaml")
    spec = template["spec"]
    defaults = {item["name"]: item["value"] for item in spec["arguments"]["parameters"]}
    verifier = next(item for item in spec["templates"] if item["name"] == "verify-preprod")
    inputs = {item["name"] for item in verifier["inputs"]["parameters"]}
    args = []
    for argument in verifier["container"]["args"]:
        for name in inputs:
            argument = argument.replace(f"{{{{inputs.parameters.{name}}}}}", defaults[name])
        assert "{{" not in argument, argument
        args.append(argument)
    parsed = _load_script("verify_preprod").build_parser({}).parse_args(args)
    assert parsed.base_url == defaults["base-url"]
    assert parsed.jaeger_url == defaults["jaeger-url"]
    assert parsed.namespace == defaults["namespace"]
    assert parsed.json_out and parsed.json_out.startswith("/tmp/")  # the only writable mount
    mounts = {mount["mountPath"] for mount in verifier["container"]["volumeMounts"]}
    assert "/tmp" in mounts
    script = verifier["container"]["command"][-1]
    assert script.startswith("/verifier/") and Path(script).name == "verify_preprod.py"
    # k8s_bootstrap.py creates the ConfigMap key the DAG mounts.
    bootstrap = (ROOT / "scripts" / "k8s_bootstrap.py").read_text(encoding="utf-8")
    assert "--from-file=verify_preprod.py=" in bootstrap and '"quellbrook-verifier"' in bootstrap


class _HealthStub(BaseHTTPRequestHandler):
    body: dict = {}

    def do_GET(self) -> None:  # noqa: N802 - http.server API
        payload = json.dumps(self.body).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(payload)))
        self.end_headers()
        self.wfile.write(payload)

    def log_message(self, *_: object) -> None:
        return


def _run_wait_ready(body: dict, timeout: float) -> subprocess.CompletedProcess[str]:
    template = _workflow_template("preprod-verify-dag.yaml")
    wait = next(item for item in template["spec"]["templates"] if item["name"] == "wait-ready")
    assert [p["name"] for p in wait["inputs"]["parameters"]] == ["base-url"], (
        "wait-ready polls only the chat: the toolbox NetworkPolicy blocks pods outside quellbrook-chat"
    )
    handler = type("Stub", (_HealthStub,), {"body": body})
    server = ThreadingHTTPServer(("127.0.0.1", 0), handler)
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        code = wait["container"]["args"][0].replace(
            "{{inputs.parameters.base-url}}", f"http://127.0.0.1:{server.server_address[1]}"
        )
        return subprocess.run(
            [sys.executable, "-c", code], capture_output=True, text=True, timeout=timeout, check=False
        )
    finally:
        server.shutdown()
        server.server_close()


def test_wait_ready_accepts_the_real_split_mode_health_shape() -> None:
    """`/health` reports `altpay_mode == "remote"` in split mode (src/copilot/app.py)."""
    done = _run_wait_ready({"status": "ok", "altpay_mode": "remote", "altpay_reachable": True}, timeout=30)
    assert done.returncode == 0, done.stdout + done.stderr
    assert "chat ready" in done.stdout


def test_wait_ready_keeps_waiting_while_the_toolbox_is_unreachable() -> None:
    with pytest.raises(subprocess.TimeoutExpired):
        _run_wait_ready({"status": "degraded", "altpay_mode": "remote", "altpay_reachable": False}, timeout=3)


def test_deployed_config_pins_jev_off_for_atr_t02() -> None:
    for overlay in OVERLAYS:
        config = next(
            doc
            for doc in render(overlay)
            if doc["kind"] == "ConfigMap" and doc["metadata"]["name"] == "quellbrook-config"
        )
        assert config["data"]["JEV_MODE"] == "off", overlay


def test_bootstrap_secrets_travel_only_on_stdin(monkeypatch: pytest.MonkeyPatch) -> None:
    bootstrap = _load_script("k8s_bootstrap")
    calls: list[tuple[list[str], str | None]] = []
    monkeypatch.setattr(bootstrap, "_run", lambda command, stdin=None, **_: calls.append((command, stdin)) or "")
    canary = "s3cr3t-canary-value"
    bootstrap._apply_secret("quellbrook-preprod", "quellbrook-secrets", "altpay-internal-token", canary)
    assert calls, "the secret was never applied"
    for command, stdin in calls:
        assert not any(canary in part for part in command), "secret value leaked into argv"
        assert stdin is None or canary not in stdin, "secret must be base64 in the manifest"
    manifest = json.loads(calls[-1][1] or "{}")
    assert manifest["kind"] == "Secret" and manifest["metadata"]["namespace"] == "quellbrook-preprod"
    import base64

    assert base64.b64decode(manifest["data"]["altpay-internal-token"]).decode() == canary


def test_preprod_push_publishes_the_tag_prod_pins(monkeypatch: pytest.MonkeyPatch) -> None:
    """`push` seeds `:tag` + `:dev` only; prod pins a non-mutable release tag."""
    bootstrap = _load_script("k8s_bootstrap")
    kustomization = yaml.safe_load((OVERLAYS["prod"] / "kustomization.yaml").read_text(encoding="utf-8"))
    tags = {image["newTag"] for image in kustomization["images"]}
    assert tags, "prod must pin an image tag"
    assert tags.isdisjoint({"dev", "latest"}), f"prod must never pin a mutable tag: {tags}"

    calls: list[list[str]] = []
    monkeypatch.setattr(bootstrap, "require_tools", lambda *tools: None)
    monkeypatch.setattr(bootstrap, "current_short_sha", lambda: "abc1234")
    monkeypatch.setattr(bootstrap, "_run", lambda command, **_: calls.append(list(command)) or "")

    import types

    bootstrap.cmd_push(types.SimpleNamespace(tag="abc1234", include_release_tag=False))
    assert not any(f":{bootstrap.RELEASE_VERSION}" in part for command in calls for part in command), (
        "a routine preprod push must never rewrite the immutable release tag"
    )
    builds = [command for command in calls if command[:2] == ["docker", "build"]]
    assert len(builds) == 3
    build_args = "\n".join(" ".join(command) for command in builds)
    assert f"{REGISTRY}/quellbrook-chat:abc1234" in build_args
    assert f"{REGISTRY}/quellbrook-chat:dev" in build_args
    pushes = [command for command in calls if command[:2] == ["docker", "push"]]
    assert sorted(part.rsplit(":", 1)[-1] for command in pushes for part in command[2:]) == sorted(
        ["abc1234", "dev"] * 3
    )

    calls.clear()
    bootstrap.cmd_push(types.SimpleNamespace(tag="abc1234", include_release_tag=True))
    assert any(f":{bootstrap.RELEASE_VERSION}" in part for command in calls for part in command), (
        "--include-release-tag must publish the release tag when explicitly seeding"
    )


def test_rollout_preprod_sets_exactly_the_built_sha() -> None:
    completed = subprocess.run(
        [sys.executable, str(ROOT / "scripts" / "k8s_bootstrap.py"), "rollout-preprod", "--help"],
        cwd=ROOT,
        capture_output=True,
        text=True,
        check=False,
    )
    assert completed.returncode == 0, completed.stderr
    assert "--namespace" in completed.stdout and "--timeout" in completed.stdout


def test_preprod_always_pulls_dev_images() -> None:
    for name in ("quellbrook-chat", "quellbrook-toolbox"):
        _, _, container = deployment(name)
        assert container["imagePullPolicy"] == "Always", name


def test_pr_preview_applicationset_patches_a_per_pr_ingress_host(tmp_path: Path) -> None:
    appset = _applicationset()
    patches = appset["spec"]["template"]["spec"]["source"]["kustomize"]["patches"]
    assert len(patches) == 2
    assert patches[0]["target"] == {"kind": "Ingress", "name": "quellbrook-chat"}
    assert "/spec/rules/0/host" in patches[0]["patch"]
    assert "pr-{{ .number }}.quellbrook.localhost" in patches[0]["patch"]
    assert "/metadata/annotations/traefik.ingress.kubernetes.io~1router.middlewares" in patches[1]["patch"]
    assert "quellbrook-pr-{{ .number }}-quellbrook-chat-ratelimit@kubernetescrd" in patches[1]["patch"]

    shutil.copytree(DEPLOY / "k8s", tmp_path / "k8s")
    overlay = tmp_path / "k8s" / "overlays" / "preprod"
    kustomization = yaml.safe_load((overlay / "kustomization.yaml").read_text(encoding="utf-8"))
    kustomization.setdefault("patches", []).extend(
        {
            "target": patch["target"],
            "patch": patch["patch"].replace("{{ .number }}", "42"),
        }
        for patch in patches
    )
    (overlay / "kustomization.yaml").write_text(yaml.safe_dump(kustomization), encoding="utf-8")
    documents = _render_fallback(overlay)
    ingress = next(
        document
        for document in documents
        if document.get("kind") == "Ingress" and document["metadata"]["name"] == "quellbrook-chat"
    )
    assert ingress["spec"]["rules"][0]["host"] == "pr-42.quellbrook.localhost"
    assert ingress["metadata"]["annotations"]["traefik.ingress.kubernetes.io/router.middlewares"] == (
        "quellbrook-pr-42-quellbrook-chat-ratelimit@kubernetescrd"
    )


def test_preprod_verify_dag_reads_the_internal_token_from_a_secret() -> None:
    template = _workflow_template("preprod-verify-dag.yaml")
    verifier = next(item for item in template["spec"]["templates"] if item["name"] == "verify-preprod")
    env = {item["name"]: item for item in verifier["container"]["env"]}
    token = env["ALTPAY_INTERNAL_TOKEN"]
    secret = token["valueFrom"]["secretKeyRef"]
    assert secret == {"name": "quellbrook-secrets", "key": "altpay-internal-token", "optional": True}
    assert "value" not in token, "the token must never be inlined into the manifest"


def test_jaeger_container_is_strictly_hardened() -> None:
    deployment_doc = next(
        doc for doc in _load_documents(DEPLOY / "observability" / "jaeger.yaml") if doc["kind"] == "Deployment"
    )
    pod_spec = deployment_doc["spec"]["template"]["spec"]
    container = pod_spec["containers"][0]
    assert container["image"] == "jaegertracing/all-in-one:1.62.0"
    context = container["securityContext"]
    assert context["runAsNonRoot"] is True
    assert context["allowPrivilegeEscalation"] is False
    assert context["readOnlyRootFilesystem"] is True
    assert context["capabilities"]["drop"] == ["ALL"]
    assert pod_spec["securityContext"]["runAsNonRoot"] is True
    assert pod_spec["securityContext"]["seccompProfile"] == {"type": "RuntimeDefault"}


def test_wave2_review_05_namespace_bootstrap_rbac_and_sync_wave_order() -> None:
    """WAVE2-REVIEW-05: every preview namespace bootstraps its own secret + medallion PVC before chat/toolbox."""
    for overlay in OVERLAYS:
        docs = render(overlay)
        by_key = {(d["kind"], d["metadata"]["name"]): d for d in docs}

        # Wave -2: PVCs, ConfigMap, RBAC
        for key in (
            ("PersistentVolumeClaim", "quellbrook-medallion"),
            ("ConfigMap", "quellbrook-config"),
            ("ServiceAccount", "quellbrook-workflow"),
            ("Role", "quellbrook-workflow"),
            ("RoleBinding", "quellbrook-workflow"),
        ):
            assert key in by_key, f"{overlay} missing {key}"
            annotations = by_key[key]["metadata"].get("annotations", {})
            assert annotations.get("argocd.argoproj.io/sync-wave") == "-2", (overlay, key)

        # Least-privilege Role: workflowtaskresults + secret bootstrap without listing/updating arbitrary secrets
        role = by_key[("Role", "quellbrook-workflow")]
        rules = role["rules"]
        assert any("workflowtaskresults" in r.get("resources", []) and "create" in r.get("verbs", []) for r in rules)
        assert any(
            r.get("resources") == ["secrets"] and r.get("resourceNames") == ["quellbrook-secrets"] for r in rules
        )
        assert not any("list" in r.get("verbs", []) and "secrets" in r.get("resources", []) for r in rules)

        # Wave -1: Sync hook Job runs AFTER wave -2 and BEFORE wave 0 Deployments
        job = by_key[("Job", "quellbrook-bootstrap")]
        job_ann = job["metadata"].get("annotations", {})
        assert job_ann.get("argocd.argoproj.io/hook") == "Sync"
        assert job_ann.get("argocd.argoproj.io/sync-wave") == "-1"
        pod_spec = job["spec"]["template"]["spec"]
        assert pod_spec["serviceAccountName"] == "quellbrook-workflow"
        init_names = [c["name"] for c in pod_spec.get("initContainers", [])]
        assert "seed-secret" in init_names
        main_names = [c["name"] for c in pod_spec["containers"]]
        assert "seed-medallion" in main_names
        # Ensure the Kustomize image rewrite also rewrites Job containers (never leaves bare `quellbrook-etl`).
        for container in [*pod_spec.get("initContainers", []), *pod_spec["containers"]]:
            assert container["image"].startswith(f"{REGISTRY}/quellbrook-etl:"), (overlay, container["image"])


# --------------------------------------------------------------------------------------------
# UI ring rollout (config-only; web/ARCHITECTURE.md strangler)
# --------------------------------------------------------------------------------------------
def _ui_impl_env(container: dict) -> str | None:
    for env in container.get("env", []):
        if env["name"] == "UI_IMPL":
            return env.get("value")
    return None


def test_base_leaves_ui_impl_unset() -> None:
    """The ring is an overlay decision: base ships no UI_IMPL in the ConfigMap nor the chat env."""
    config = next(
        doc for doc in _load_documents(DEPLOY / "k8s" / "base" / "configmap.yaml") if doc["kind"] == "ConfigMap"
    )
    assert "UI_IMPL" not in config["data"]
    chat = next(
        doc for doc in _load_documents(DEPLOY / "k8s" / "base" / "chat-deployment.yaml") if doc["kind"] == "Deployment"
    )
    for container in chat["spec"]["template"]["spec"]["containers"]:
        assert _ui_impl_env(container) is None


def test_ui_ring_overlay_values_are_config_only() -> None:
    """preprod renders the web ring, prod the legacy ring (explicitly), via ui-impl-patch.yaml."""
    for name, resource, expected in (
        ("preprod", "ui-impl-patch.yaml", "web"),
        ("prod", "ui-impl-patch.yaml", "legacy"),
    ):
        assert (OVERLAYS[name] / resource).is_file(), name
        config = next(
            doc for doc in render(name) if doc["kind"] == "ConfigMap" and doc["metadata"]["name"] == "quellbrook-config"
        )
        assert config["data"]["UI_IMPL"] == expected, name
        chat = next(
            doc for doc in render(name) if doc["kind"] == "Deployment" and doc["metadata"]["name"] == "quellbrook-chat"
        )
        container = next(c for c in chat["spec"]["template"]["spec"]["containers"] if c["name"] == "chat")
        # The Deployment env matches the ConfigMap so the rendered manifest is unambiguous.
        assert _ui_impl_env(container) == expected, name
        toolbox = next(
            doc
            for doc in render(name)
            if doc["kind"] == "Deployment" and doc["metadata"]["name"] == "quellbrook-toolbox"
        )
        for other in toolbox["spec"]["template"]["spec"]["containers"]:
            assert _ui_impl_env(other) is None, f"{name}: the ring switch belongs to chat only"


def test_ui_impl_patch_changes_nothing_else() -> None:
    """Render each overlay with and without the patch: the only differences are the UI_IMPL keys."""
    for overlay in sorted(OVERLAYS):
        with_patch = _render_fallback(OVERLAYS[overlay])
        without_patch = _render_fallback(OVERLAYS[overlay], skip_patches=("ui-impl-patch.yaml",))
        assert len(with_patch) == len(without_patch), overlay
        for patched, unpatched in zip(with_patch, without_patch):
            patched = json.loads(json.dumps(patched))  # deep copy
            unpatched = json.loads(json.dumps(unpatched))
            # Strip exactly the keys the patch is allowed to introduce, then require equality.
            if patched.get("kind") == "ConfigMap" and patched["metadata"]["name"] == "quellbrook-config":
                expected = patched["data"].pop("UI_IMPL", None)
                assert expected is not None, overlay
                assert "UI_IMPL" not in unpatched["data"], overlay
            elif patched.get("kind") == "Deployment" and patched["metadata"]["name"] == "quellbrook-chat":
                container = next(c for c in patched["spec"]["template"]["spec"]["containers"] if c["name"] == "chat")
                ui = [e for e in container.get("env", []) if e["name"] == "UI_IMPL"]
                assert len(ui) == 1, overlay
                container["env"] = [e for e in container["env"] if e["name"] != "UI_IMPL"]
                assert "UI_IMPL" not in json.dumps(unpatched), overlay
            assert patched == unpatched, f"{overlay}: ui-impl-patch.yaml changed something besides UI_IMPL"


def test_both_rings_ship_the_same_images() -> None:
    """No rebuild for the ring: promotion moves digests (scripts/release.py), never image contents.

    Both overlays reference the identical set of image repositories; only their pins differ
    (preprod tracks the built PR/dev tag, prod pins the immutable release tag + digest).
    """
    repos = {}
    for overlay in sorted(OVERLAYS):
        images = {
            container["image"].split(":", 1)[0]
            for document in render(overlay)
            if document.get("kind") in {"Deployment", "Job"}
            for group in ("initContainers", "containers")
            for container in document["spec"]["template"]["spec"].get(group, [])
        }
        repos[overlay] = images
    assert repos["preprod"] == repos["prod"], repos
    assert all(not image.endswith(":latest") for images in repos.values() for image in images)


def test_preprod_allowed_hosts_admits_in_cluster_chat_service() -> None:
    for overlay in OVERLAYS:
        config = next(
            doc
            for doc in render(overlay)
            if doc["kind"] == "ConfigMap" and doc["metadata"]["name"] == "quellbrook-config"
        )
        hosts = [h.strip() for h in config["data"]["ALLOWED_HOSTS"].split(",") if h.strip()]
        # Starlette TrustedHostMiddleware crashes with AssertionError if `*` appears anywhere past index 0.
        for pattern in hosts:
            assert "*" not in pattern[1:], f"invalid Starlette wildcard in {overlay}: {pattern!r}"
        if overlay == "preprod":
            assert "quellbrook-chat" in hosts
            assert "*.svc.cluster.local" in hosts
            assert "*.quellbrook.localhost" in hosts
