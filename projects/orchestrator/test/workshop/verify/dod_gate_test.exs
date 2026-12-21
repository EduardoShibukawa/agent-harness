defmodule Workshop.Verify.DodGateTest do
  use ExUnit.Case
  alias Mix.Tasks.Workshop.Gate
  alias Workshop.Verify.DodGate

  @required ~w(ac_results receipt tree_hash trace_id span_id implementer reviewer review_verdict docs_updated)a

  # SPEC-H66:AC-4 — the one fully satisfied evidence map reused by every case below.
  defp valid do
    %{
      ac_results: [%{verdict: :pass, exit_code: 0, tests_run: 3, output_digest: "blake3:aa"}],
      receipt: %{verdict: "PASS", receipt_hash: "h", working_tree_hash: "tree-1", tests_run: 3},
      tree_hash: "tree-1",
      tests_skipped: false,
      docs_updated: true,
      docs_reason: nil,
      trace_id: "trace-1",
      span_id: "span-1",
      implementer: "alice",
      reviewer: "bob",
      review_verdict: :pass,
      risk_class: :medium,
      human_approval: false,
      open_escalations: []
    }
  end

  defp write_json(prefix, term) do
    path = Path.join(System.tmp_dir!(), "#{prefix}_#{:erlang.unique_integer([:positive])}.json")
    File.write!(path, JSON.encode!(term))
    on_exit(fn -> File.rm(path) end)
    path
  end

  # SPEC-H66:AC-8 — DoD verdicts require recorded evidence; no claim without receipt.
  test "complete evidence passes" do
    assert {:ok, %{verdict: "PASS"}} = DodGate.check(valid())
  end

  test "every weak item fails closed with its reason atom" do
    cases = [
      {:ac_missing, Map.delete(valid(), :ac_results)},
      {:ac_failed, put_in(valid(), [:ac_results, Access.at(0), :exit_code], 1)},
      {:receipt_missing, Map.delete(valid(), :receipt)},
      {:receipt_invalid, put_in(valid(), [:receipt, :tests_run], 0)},
      {:receipt_stale, put_in(valid(), [:receipt, :working_tree_hash], "tree-2")},
      {:tests_skipped, Map.put(valid(), :tests_skipped, true)},
      {:docs_missing, Map.put(valid(), :docs_updated, false)},
      {:trace_missing, Map.put(valid(), :span_id, "")},
      {:review_missing, Map.put(valid(), :reviewer, "alice")},
      {:approval_missing, Map.put(valid(), :risk_class, :high)},
      {:open_escalation, Map.put(valid(), :open_escalations, [%{id: "esc-1"}])}
    ]

    for {reason, evidence} <- cases do
      assert {:error, reasons} = DodGate.check(evidence)
      assert reason in reasons, "expected #{reason}, got #{inspect(reasons)}"
    end
  end

  test "bounded property: empty or partially-stripped evidence never yields PASS" do
    assert {:error, reasons} = DodGate.check(%{})
    assert :ac_missing in reasons and :receipt_missing in reasons and :trace_missing in reasons
    assert {:error, _} = DodGate.check(nil)

    for key <- @required do
      refute match?({:ok, _}, DodGate.check(Map.delete(valid(), key))), "removing #{key} passed"
    end
  end

  test "mix task passes a valid JSON file (exit 0) and ignores unknown keys" do
    path = write_json("gate_pass", Map.put(valid(), "unknown_key", "ignored"))
    assert {0, output} = Gate.evaluate(path)
    assert JSON.decode!(output) == %{"verdict" => "PASS"}
  end

  test "mix task fails a weak JSON file (exit 1) with its reason" do
    path = write_json("gate_fail", Map.delete(valid(), :receipt))
    assert {1, output} = Gate.evaluate(path)
    assert JSON.decode!(output)["reasons"] == ["receipt_missing"]
  end

  test "mix task exits 2 on unreadable evidence" do
    assert {2, output} = Gate.evaluate("/nonexistent/evidence.json")
    assert JSON.decode!(output)["verdict"] == "ERROR"
  end
end
