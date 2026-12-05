from gauntlet.decision import decide


def test_checks_green_is_pass():
    d = decide(
        passed=True,
        rounds_used=1,
        max_rounds=3,
        elapsed_seconds=10,
        timeout_seconds=900,
        spent_usd=0.1,
        budget_usd=2.0,
    )
    assert (d.outcome, d.reason_code, d.terminal) == ("PASS", "CHECKS_GREEN", True)


def test_failed_checks_with_budget_is_fix():
    d = decide(
        passed=False,
        rounds_used=1,
        max_rounds=3,
        elapsed_seconds=10,
        timeout_seconds=900,
        spent_usd=0.1,
        budget_usd=2.0,
    )
    assert (d.outcome, d.reason_code, d.terminal) == ("FIX", "CHECKS_FAILED", False)


def test_blocked_escalates_even_when_checks_fail():
    d = decide(
        passed=False,
        blocked=True,
        rounds_used=1,
        max_rounds=3,
        elapsed_seconds=10,
        timeout_seconds=900,
        spent_usd=0.1,
        budget_usd=2.0,
    )
    assert (d.outcome, d.reason_code) == ("ESCALATE", "BLOCKED")


def test_limits_stop_with_explicit_reason():
    base = dict(
        passed=False,
        rounds_used=3,
        max_rounds=3,
        elapsed_seconds=10,
        timeout_seconds=900,
        spent_usd=0.1,
        budget_usd=2.0,
    )
    assert decide(**base).reason_code == "MAX_ROUNDS"
    assert decide(**{**base, "rounds_used": 1, "spent_usd": 2.0}).reason_code == "BUDGET"
    assert decide(**{**base, "rounds_used": 1, "elapsed_seconds": 901}).reason_code == "TIMEOUT"


def test_dry_run_is_terminal_stop():
    d = decide(
        passed=True,
        rounds_used=1,
        max_rounds=3,
        elapsed_seconds=1,
        timeout_seconds=900,
        spent_usd=0.0,
        budget_usd=2.0,
        dry_run=True,
    )
    assert (d.outcome, d.reason_code, d.terminal) == ("STOP", "DRY_RUN", True)


def test_critical_finding_escalates():
    d = decide(
        passed=True,
        critical_finding=True,
        rounds_used=1,
        max_rounds=3,
        elapsed_seconds=1,
        timeout_seconds=900,
        spent_usd=0.0,
        budget_usd=2.0,
    )
    assert (d.outcome, d.reason_code) == ("ESCALATE", "CRITICAL_FINDING")


def test_scope_violation_escalates_even_when_checks_fail():
    d = decide(
        passed=False,
        scope_violation=True,
        rounds_used=1,
        max_rounds=3,
        elapsed_seconds=1,
        timeout_seconds=900,
        spent_usd=0.0,
        budget_usd=2.0,
    )
    assert (d.outcome, d.reason_code, d.terminal) == ("ESCALATE", "SCOPE_VIOLATION", True)
