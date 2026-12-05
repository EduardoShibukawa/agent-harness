from gauntlet.redaction import redact, redact_json


def test_redacts_obvious_secret_patterns():
    sk = "sk-" + "abcdefgh1234"
    ghp = "ghp_" + "abcdefghijklmnop"
    text = f"key={sk} token={ghp}"
    out = redact(text)
    assert sk not in out
    assert ghp not in out
    assert out.count("[REDACTED]") == 2


def test_redacts_env_assignments():
    out = redact("API_KEY=supersecret OTHER=ok")
    assert "supersecret" not in out
    assert "API_KEY=[REDACTED]" in out
    assert "OTHER=ok" in out


def test_redacts_token_with_underscores():
    # Tokens com underscores precisam ser mascarados (invariante 2: zero vazamento).
    ghp = "ghp_" + "fake_gauntlet_secret_456"
    out = redact(f"api_key = '{ghp}'")
    assert ghp not in out
    assert "[REDACTED]" in out


def test_redact_json_is_recursive():
    payload = {"a": ["Bearer abcdefghij", {"b": "PASSWORD=hunter2"}], "n": 1}
    out = redact_json(payload)
    assert out["a"][0] == "Bearer [REDACTED]"
    assert out["a"][1]["b"] == "PASSWORD=[REDACTED]"
    assert out["n"] == 1
