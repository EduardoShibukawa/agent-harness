"""The homelab rules in .gitleaks.toml catch what they claim and allow what they allow.

Literal addresses and machine names are built from parts so that this file does
not trip the scan it tests. Python's `re` stands in for gitleaks' RE2; the
patterns use only the syntax both engines share.
"""

import re
import tomllib
from pathlib import Path

import pytest

CONFIG = tomllib.loads((Path(__file__).resolve().parents[2] / ".gitleaks.toml").read_text())
RULES = {rule["id"]: rule for rule in CONFIG["rules"]}


def findings(rule_id: str, text: str) -> list[str]:
    rule = RULES[rule_id]
    pattern = re.compile(rule["regex"])
    group = rule.get("secretGroup", 0)
    allow = [re.compile(r) for r in rule.get("allowlist", {}).get("regexes", [])]
    found = []
    for match in pattern.finditer(text):
        secret = match.group(group)
        if not any(a.search(secret) for a in allow):
            found.append(secret)
    return found


PRIV = "192." + "168.1.10"
PUB = "203." + "45.67.89"  # not a documentation range
MAC = "alice" + "s-Mac" + "Book-Pro"


@pytest.mark.parametrize(
    "rule_id,text",
    [
        ("homelab-private-ipv4", f"server at {PRIV}."),
        ("homelab-private-ipv4", f"server at {PRIV}, then"),
        ("homelab-private-ipv4", f"url http://{PRIV}:8080/x"),
        ("homelab-public-ipv4", f"box {PUB}."),
        ("homelab-public-ipv4", f"box {PUB} up"),
        ("homelab-hostname", "ssh nas" + ".lan now"),
        ("homelab-hostname", "node box.tail1234" + ".ts" + ".net"),
        ("homelab-hostname", f"machine {MAC}.local"),
        ("homelab-host-port-url", "see http://grafana" + ".home.arpa:3000/d"),
    ],
)
def test_rule_flags(rule_id, text):
    assert findings(rule_id, text), f"{rule_id} missed: {text!r}"


@pytest.mark.parametrize(
    "rule_id,text",
    [
        ("homelab-private-ipv4", "version 10.2.3.4.5 of the tool"),
        ("homelab-public-ipv4", "loopback 127.0.0.1 and 0.0.0.0"),
        ("homelab-public-ipv4", "docs use 192.0.2.10 and 198.51.100.7"),
        ("homelab-public-ipv4", f"private {PRIV} is the other rule's"),
        ("homelab-host-port-url", "http://localhost:8080 and http://127.0.0.1:8000"),
        ("homelab-host-port-url", "https://example.com:443/path"),
    ],
)
def test_rule_allows(rule_id, text):
    assert findings(rule_id, text) == []


def test_hash_field_allowlist_matches_only_the_field():
    assert CONFIG["allowlist"]["regexTarget"] == "match"


def test_vendored_deps_path_is_scoped_to_projects():
    paths = [re.compile(p) for p in CONFIG["allowlist"]["paths"]]
    assert any(p.search("projects/orchestrator/deps/x/mix.exs") for p in paths)
    assert not any(p.search("crates/deps/notes.md") for p in paths)
