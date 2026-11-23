"""Deterministic gate for the cross-module ``cross_phase_contract_mismatch`` recurrence.

Three delivery manifests consume one shared, cross-phase contract: the container images built and
pushed by the laptop/CI phase, and the Argo ``templateRef`` wiring between the two workflow DAGs.

  * ``deploy/argocd/applicationset-preprod-pr.yaml``   – Argo CD PR previews
  * ``deploy/argo-workflows/medallion-etl-dag.yaml``   – ETL DAG (the ``templateRef`` target)
  * ``deploy/argo-workflows/preprod-verify-dag.yaml``  – verifier DAG (the ``templateRef`` caller)

Each was patched once in review (``WAVE2-REVIEW-01/02/03``, all ``cross_phase_contract_mismatch``),
which the reflection pass flags as a cross-module recurrence. This test promotes that recurrence to
a gate (GOV-003 §4 "promote-to-check"): if any consumer drifts from the canonical image contract
(registry + service names) or from the cross-manifest DAG wiring, it fails here instead of being
rediscovered in review.

The canonical contract is derived from the preprod overlay — the source of truth that the build
phase pushes to — so moving the registry consistently across every consumer stays green.

**Zero cluster, zero model.** Reads the YAML manifests only; no network, no ``kubectl``, no mocks.
"""

from __future__ import annotations

from pathlib import Path

import pytest
import yaml

ROOT = Path(__file__).resolve().parents[1]

APPLICATIONSET = "deploy/argocd/applicationset-preprod-pr.yaml"
ETL_DAG = "deploy/argo-workflows/medallion-etl-dag.yaml"
VERIFY_DAG = "deploy/argo-workflows/preprod-verify-dag.yaml"
PREPROD_OVERLAY = "deploy/k8s/overlays/preprod/kustomization.yaml"


def _docs(rel: str) -> list[dict]:
    return [doc for doc in yaml.safe_load_all((ROOT / rel).read_text(encoding="utf-8")) if doc]


def _one(rel: str) -> dict:
    documents = _docs(rel)
    assert len(documents) == 1, f"expected a single YAML document in {rel}, got {len(documents)}"
    return documents[0]


def _template(spec: dict, name: str) -> dict:
    return next(item for item in spec["templates"] if item["name"] == name)


def _params(spec: dict) -> dict[str, str]:
    return {item["name"]: item.get("value") for item in spec["arguments"]["parameters"]}


def _canonical_contract() -> tuple[set[str], str]:
    """Return (canonical image base names, registry) from the preprod overlay's `images:` list."""
    images = _one(PREPROD_OVERLAY)["images"]
    names = {image["name"] for image in images}
    registries = {image["newName"].rsplit("/", 1)[0] for image in images}
    assert len(registries) == 1, f"preprod overlay images span more than one registry: {sorted(registries)}"
    assert names, "preprod overlay declares no images to build"
    return names, registries.pop()


def _image_name(image: str, registry: str, names: set[str]) -> str:
    """Validate an image reference against the contract and return its service base name."""
    prefix = f"{registry}/"
    assert image.startswith(prefix), f"image {image!r} is not from the canonical registry {registry!r}"
    name, sep, tag = image[len(prefix) :].rpartition(":")
    assert sep and tag, f"image {image!r} has no <name>:<tag> after the registry"
    assert name in names, f"image service {name!r} is not in the canonical set {sorted(names)}"
    return name


# --------------------------------------------------------------------------------------------------
# The three consumers, each kept consistent with the same derived contract.
# --------------------------------------------------------------------------------------------------
def test_applicationset_images_are_keyed_canonical_images() -> None:
    """WAVE2-REVIEW-01: a bare image is silently ignored by `kustomize edit set image`."""
    names, registry = _canonical_contract()
    source = _one(APPLICATIONSET)["spec"]["template"]["spec"]["source"]["kustomize"]
    parsed: dict[str, str] = {}
    for entry in source["images"]:
        key, sep, value = entry.partition("=")
        assert sep == "=", f"ApplicationSet image must be keyed '<name>=<newName>:<tag>', got {entry!r}"
        assert _image_name(value, registry, names) == key, (
            f"ApplicationSet image {entry!r} does not reference canonical image {key!r}"
        )
        _, _, tag = value.rpartition(":")
        assert "{{ .head_short_sha }}" in tag, f"PR image tag must be the immutable head SHA, got {entry!r}"
        parsed[key] = value
    assert set(parsed) == names, (
        f"ApplicationSet images {sorted(parsed)} drifted from the overlay images {sorted(names)}"
    )


def test_both_dags_reference_canonical_images() -> None:
    """WAVE2-REVIEW-02/03: both DAGs must pull the chat/ETL images the build phase actually pushed."""
    names, registry = _canonical_contract()

    etl_params = _params(_one(ETL_DAG)["spec"])
    assert _image_name(etl_params["image"], registry, names) == "quellbrook-etl"

    verify_params = _params(_one(VERIFY_DAG)["spec"])
    assert _image_name(verify_params["image"], registry, names) == "quellbrook-etl"
    assert _image_name(verify_params["chat-image"], registry, names) == "quellbrook-chat"


def test_verify_dag_wires_to_the_declared_medallion_template() -> None:
    """A ``templateRef`` caller and its target must agree on name, template and parameter names."""
    verify_spec = _one(VERIFY_DAG)["spec"]
    medallion = _one(ETL_DAG)
    medallion_spec = medallion["spec"]

    ref = _template(verify_spec, "preprod-verify")["dag"]
    run_etl = next(task for task in ref["tasks"] if task["name"] == "run-etl")["templateRef"]
    assert ref["tasks"][0]["name"] == "wait-ready", "run-etl must follow wait-ready"
    assert run_etl["name"] == medallion["metadata"]["name"]
    assert run_etl["template"] in {item["name"] for item in medallion_spec["templates"]}
    assert run_etl.get("clusterScope") is True, "the ETL DAG is a cluster-scoped WorkflowTemplate"
    assert "namespace" not in medallion["metadata"], "a ClusterWorkflowTemplate must not be namespaced"

    expected_params = [item["name"] for item in medallion_spec["arguments"]["parameters"]]
    run_etl_args = next(task for task in ref["tasks"] if task["name"] == "run-etl")["arguments"]["parameters"]
    assert [item["name"] for item in run_etl_args] == expected_params, (
        "run-etl must pass exactly the parameters the ETL template declares"
    )

    stage = _template(medallion_spec, "etl-stage")
    assert stage["container"]["image"] == "{{workflow.parameters.image}}"


def test_verify_dag_reaches_the_chat_through_the_chat_image() -> None:
    """WAVE2-REVIEW-02: the toolbox NetworkPolicy admits only chat pods; verify through chat."""
    spec = _one(VERIFY_DAG)["spec"]
    params = _params(spec)
    assert "quellbrook-chat" in params["base-url"], f"base-url {params['base-url']!r} must point at the chat service"
    for name in ("wait-ready", "verify-preprod"):
        container = _template(spec, name)["container"]
        assert container["image"] == "{{workflow.parameters.chat-image}}", (
            f"{name} must run in the chat image so it is admitted by the chat NetworkPolicy"
        )


if __name__ == "__main__":  # pragma: no cover - allows direct `python test_...py` execution
    raise SystemExit(pytest.main([__file__, "-q"]))
