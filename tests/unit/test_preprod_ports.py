import json
import subprocess

import pytest

from scripts.preprod_ports import PreprodPortError, require_live_model_ports


def test_runtime_model_ports_must_match_configmap_and_networkpolicy(monkeypatch) -> None:
    resources = {
        "configmap/quellbrook-config": {
            "data": {
                "LLM_BASE_URL": "http://host.k3d.internal:18080/v1",
                "LAYA_BASE_URL": "http://host.k3d.internal:18090/v1/systemone",
            }
        },
        "networkpolicy/quellbrook-chat-host-model-egress": {
            "spec": {"egress": [{"ports": [{"protocol": "TCP", "port": 18080}, {"protocol": "TCP", "port": 18090}]}]}
        },
    }

    def run(command, **_kwargs):
        resource = next(arg for arg in command if arg.startswith(("configmap/", "networkpolicy/")))
        return subprocess.CompletedProcess(command, 0, json.dumps(resources[resource]), "")

    monkeypatch.setattr(subprocess, "run", run)
    require_live_model_ports(18080, 18090)
    with pytest.raises(PreprodPortError, match="differ from live"):
        require_live_model_ports(18081, 18090)
