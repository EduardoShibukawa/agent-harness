defmodule Workshop.Merge.FailureTest do
  use ExUnit.Case
  alias Workshop.Merge.Failure

  # SPEC-H64:AC-5 — high/critical failures revert first; fix-forward needs explicit low-risk approval.
  test "policy/2 defaults to revert-first and allows fix-forward only when approved" do
    assert Failure.policy(:high) == :revert_first
    assert Failure.policy(:critical) == :revert_first
    assert Failure.policy(:low) == :revert_first
    assert Failure.policy(:low, fix_forward_approved: true) == :fix_forward
    assert Failure.policy(:high, fix_forward_approved: true) == :revert_first
  end

  # SPEC-H64:AC-5 — root-cause classification is deterministic.
  test "root_cause/1 classifies known failure kinds" do
    assert Failure.root_cause(:test_failure) == "regression"
    assert Failure.root_cause(:flake) == "flaky_test"
    assert Failure.root_cause(:secret_leak) == "secret_leak"
    assert Failure.root_cause(:something_else) == "unknown"
  end

  # SPEC-H64:AC-5 — proposal requires evidence and a regression test, carries provenance,
  # never changes thresholds, and rejects protected paths.
  test "proposal/1 carries provenance and rejects missing evidence, missing test or protected paths" do
    base = %{
      mechanism: "merge:test_failure",
      root_cause: "regression",
      evidence: [".storage/verify/runs/r1.json"],
      regression_test: "test/workshop/merge/failure_test.exs",
      eval_case: "eval/case.json",
      provenance: %{source: "verify", trace_id: "abc"},
      paths: ["projects/orchestrator/test/workshop/merge/failure_test.exs"]
    }

    assert {:ok, p} = Failure.proposal(base)
    assert p.threshold_change == false and p.status == "proposed"
    assert p.provenance.source == "verify"
    assert Failure.context_entry(p).learning == base.regression_test

    assert {:error, :missing_evidence} = Failure.proposal(%{base | evidence: []})
    assert {:error, :missing_regression_test} = Failure.proposal(%{base | regression_test: nil})

    assert {:error, :protected_path} =
             Failure.proposal(%{base | paths: ["crates/hkit-core/src/lib.rs"]})
  end
end
