defmodule Mix.Tasks.Workshop.Gate do
  @moduledoc """
  mix workshop.gate --evidence <file.json> — fail-closed Definition of Done gate.

  Maps the file's known string keys to the evidence `Workshop.Verify.DodGate` expects and
  prints the JSON result. Exits 0 only on PASS, 1 on FAIL, 2 if the file cannot be read.
  """
  use Mix.Task
  @requirements ["app.start"]
  @shortdoc "Check a Definition of Done evidence file (exit 0 only on PASS)"

  alias Workshop.Verify.DodGate

  @switches [evidence: :string]
  @verdicts %{"pass" => :pass, "fail" => :fail, "error" => :error}
  @risk_classes %{"low" => :low, "medium" => :medium, "high" => :high, "critical" => :critical}

  @impl Mix.Task
  def run(args) do
    {opts, _rest, _invalid} = OptionParser.parse(args, strict: @switches)
    {exit_code, output} = evaluate(Keyword.get(opts, :evidence))
    IO.puts(output)
    if exit_code != 0, do: System.halt(exit_code)
  end

  # Reads `path` and returns `{exit_code, json_output}` without halting (0 PASS, 1 FAIL,
  # 2 unreadable), so the gate stays testable without spawning a second `mix` process.
  @spec evaluate(String.t() | nil) :: {0 | 1 | 2, String.t()}
  def evaluate(path) do
    case load(path) do
      {:ok, raw} ->
        case DodGate.check(evidence_from(raw)) do
          {:ok, result} -> {0, JSON.encode!(result)}
          {:error, reasons} -> {1, JSON.encode!(fail(reasons))}
        end

      {:error, message} ->
        {2, JSON.encode!(%{verdict: "ERROR", error: message})}
    end
  end

  defp fail(reasons), do: %{verdict: "FAIL", reasons: Enum.map(reasons, &Atom.to_string/1)}

  defp load(nil), do: {:error, "missing --evidence <file.json>"}

  defp load(path) do
    with {:ok, body} <- File.read(path),
         {:ok, raw} <- JSON.decode(body) do
      if is_map(raw), do: {:ok, raw}, else: {:error, "evidence must be a JSON object"}
    else
      {:error, reason} -> {:error, "cannot read evidence: #{inspect(reason)}"}
    end
  end

  defp evidence_from(raw) do
    %{
      ac_results: ac_results(Map.get(raw, "ac_results")),
      receipt: receipt(Map.get(raw, "receipt")),
      tree_hash: Map.get(raw, "tree_hash"),
      tests_skipped: Map.get(raw, "tests_skipped") == true,
      docs_updated: Map.get(raw, "docs_updated") == true,
      docs_reason: Map.get(raw, "docs_reason"),
      trace_id: Map.get(raw, "trace_id"),
      span_id: Map.get(raw, "span_id"),
      implementer: Map.get(raw, "implementer"),
      reviewer: Map.get(raw, "reviewer"),
      review_verdict: verdict(Map.get(raw, "review_verdict")),
      risk_class: risk_class(Map.get(raw, "risk_class")),
      human_approval: Map.get(raw, "human_approval") == true,
      open_escalations: escalations(Map.get(raw, "open_escalations"))
    }
  end

  defp ac_results(list) when is_list(list), do: Enum.map(list, &ac_result/1)
  defp ac_results(_not_a_list), do: nil

  defp ac_result(raw) when is_map(raw) do
    %{
      verdict: verdict(Map.get(raw, "verdict")),
      exit_code: Map.get(raw, "exit_code"),
      tests_run: Map.get(raw, "tests_run"),
      output_digest: Map.get(raw, "output_digest")
    }
  end

  defp ac_result(_not_a_map), do: %{}

  defp receipt(raw) when is_map(raw) do
    %{
      verdict: Map.get(raw, "verdict"),
      receipt_hash: Map.get(raw, "receipt_hash"),
      working_tree_hash: Map.get(raw, "working_tree_hash"),
      tests_run: Map.get(raw, "tests_run")
    }
  end

  defp receipt(_not_a_map), do: nil
  defp verdict(value), do: Map.get(@verdicts, value)
  defp risk_class(value), do: Map.get(@risk_classes, value)

  defp escalations(list) when is_list(list), do: list
  defp escalations(_not_a_list), do: []
end
