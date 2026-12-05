from gauntlet.verifier import hkit_check, run_commands


def test_successful_command():
    result = run_commands(["printf ok"], run_id="r", round_number=1, timeout_seconds=5)
    assert result["passed"] is True
    assert result["checks"][0]["exit_code"] == 0
    assert "ok" in result["checks"][0]["excerpt"]


def test_failed_command():
    result = run_commands(["exit 3"], run_id="r", round_number=1, timeout_seconds=5)
    assert result["passed"] is False
    assert result["checks"][0]["exit_code"] == 3


def test_redacts_command_output():
    secret = "sk-" + "abcdefgh1234"
    result = run_commands([f"printf '{secret}'"], run_id="r", round_number=1, timeout_seconds=5)
    assert secret not in result["checks"][0]["excerpt"]
    assert result["redacted"] is True


def test_dry_run_does_not_execute():
    result = run_commands(["exit 9"], run_id="r", round_number=1, timeout_seconds=5, dry_run=True)
    assert result["passed"] is True
    assert result["dry_run"] is True
    assert result["checks"][0]["exit_code"] is None
    assert result["checks"][0]["excerpt"] == "[dry-run]"


def test_named_check_preserves_name():
    result = run_commands(
        [{"name": "hkit-verify", "command": "true"}], run_id="r", round_number=1, timeout_seconds=5
    )
    assert result["checks"][0]["name"] == "hkit-verify"
    assert result["checks"][0]["command"] == "true"


def test_hkit_check_disabled_by_default():
    assert hkit_check({}) is None
    assert hkit_check({"verify": {"hkit_verify": False}}) is None


def test_hkit_check_enabled_uses_default_command():
    check = hkit_check({"verify": {"hkit_verify": True}})
    assert check["name"] == "hkit-verify"
    assert "hkit verify" in check["command"]


def test_hkit_check_honors_custom_command():
    check = hkit_check({"verify": {"hkit_verify": True, "hkit_command": "fake-hkit verify"}})
    assert check["command"] == "fake-hkit verify"


def test_timeout_is_captured():
    result = run_commands(["sleep 2"], run_id="r", round_number=1, timeout_seconds=0.2)
    assert result["passed"] is False
    assert result["checks"][0]["exit_code"] == 124
    assert "TIMEOUT" in result["checks"][0]["excerpt"]
