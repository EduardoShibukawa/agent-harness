defmodule Workshop.Eval.Recorder do
  @dir ".storage/orchestrator/eval"

  defp root do
    Application.get_env(:workshop, :storage_root, File.cwd!())
  end

  def append(r) do
    d = Path.join([root(), @dir])
    File.mkdir_p!(d)

    File.write!(Path.join([d, "eval_#{Date.utc_today()}.jsonl"]), JSON.encode!(r) <> "\n", [
      :append
    ])

    :ok
  end

  def compute_decision(task) do
    d = Path.join([root(), @dir])
    if not File.dir?(d), do: {:error, :insufficient_data}

    rs =
      File.ls!(d)
      |> Enum.filter(&String.ends_with?(&1, ".jsonl"))
      |> Enum.flat_map(fn f ->
        File.read!(Path.join([d, f])) |> String.split("\n", trim: true)
      end)
      |> Enum.map(&JSON.decode!/1)
      |> Enum.map(fn r -> Enum.into(r, %{}, fn {k, v} -> {String.to_existing_atom(k), v} end) end)
      |> Enum.filter(&(&1[:task] == task))

    # Single-call records have code_mode_tokens_ratio == nil
    # Code-mode records have code_mode_tokens_ratio != nil
    sc_records = Enum.filter(rs, &(&1[:code_mode_tokens_ratio] == nil))
    cm_records = Enum.filter(rs, &(&1[:code_mode_tokens_ratio] != nil))

    if length(cm_records) < 3, do: {:error, :insufficient_data}

    # Median code-mode token ratio
    med =
      Enum.sort(Enum.map(cm_records, & &1[:code_mode_tokens_ratio]))
      |> Enum.at(div(length(cm_records), 2))

    # Single-call pass rate (using pass_at_1)
    sc_pass = Enum.count(sc_records, &(&1[:pass_at_1] == true))
    sr = if length(sc_records) > 0, do: sc_pass / length(sc_records), else: 0

    # Code-mode pass rate (using pass_at_repair for final result)
    cm_pass = Enum.count(cm_records, &(&1[:pass_at_repair] == true))
    cr = if length(cm_records) > 0, do: cm_pass / length(cm_records), else: 0

    dec = if med <= 0.70 and cr >= sr - 0.05, do: :keep, else: :drop

    {:ok,
     %{
       task: task,
       median_ratio: med,
       single_call_pass_rate: sr,
       code_mode_pass_rate: cr,
       decision: dec,
       single_call_sample: length(sc_records),
       code_mode_sample: length(cm_records)
     }}
  end

  @doc "Attaches an eval record to a trace/span; rejects malformed IDs."
  @spec attach(map(), map()) :: {:ok, map()} | {:error, :invalid_trace_context}
  def attach(record, %{trace_id: tid, span_id: sid}) when is_binary(tid) and is_binary(sid) do
    if Regex.match?(~r/^[0-9a-f]{32}$/, tid) and Regex.match?(~r/^[0-9a-f]{16}$/, sid) do
      {:ok, Map.merge(record, %{trace_id: tid, span_id: sid})}
    else
      {:error, :invalid_trace_context}
    end
  end

  def attach(_record, _span), do: {:error, :invalid_trace_context}

  @doc "Mines compact span summaries without attributes or content."
  @spec mine([map()], keyword()) :: [map()]
  def mine(spans, opts \\ []) when is_list(spans) do
    name = Keyword.get(opts, :name)
    status = Keyword.get(opts, :status)

    spans
    |> Enum.filter(fn s ->
      (is_nil(name) or s.name == name) and (is_nil(status) or s.status == status)
    end)
    |> Enum.map(fn s ->
      dur =
        if s.end_time_ns && s.end_time_ns > s.start_time_ns,
          do: div(s.end_time_ns - s.start_time_ns, 1_000_000),
          else: nil

      %{
        trace_id: s.trace_id,
        span_id: s.span_id,
        parent_span_id: s.parent_span_id,
        name: s.name,
        status: s.status,
        duration_ms: dur
      }
    end)
  end

  @doc "Turns a failed eval record into a redacted dataset case (summary only)."
  @spec dataset_case(map(), [map()]) :: map()
  def dataset_case(record, spans \\ []) when is_map(record) do
    pass1 = v(record, :pass_at_1)
    pass_repair = v(record, :pass_at_repair)

    %{
      "redacted" => true,
      "failed" => pass1 == false or pass_repair == false,
      "task" => v(record, :task),
      "trace_id" => v(record, :trace_id),
      "span_id" => v(record, :span_id),
      "metrics" => %{
        "pass_at_1" => pass1,
        "pass_at_repair" => pass_repair,
        "attempts" => v(record, :attempts),
        "tokens" => v(record, :tokens),
        "wall_ms" => v(record, :wall_ms)
      },
      "spans" => Enum.map(spans, fn s -> %{"name" => s.name, "status" => to_string(s.status)} end)
    }
  end

  @doc "Score-gaming guardrails for eval datasets."
  @spec guardrails() :: [String.t()]
  def guardrails do
    [
      "deterministic checks never replaced by LLM judges",
      "hidden suite with executed-test receipt",
      "independent grader; agent self-report is not evidence",
      "fixed sample size before keep/drop decision",
      "failed traces are redacted before selection",
      "no raw prompts, outputs or secrets in dataset cases"
    ]
  end

  defp v(record, key) do
    case Map.fetch(record, key) do
      {:ok, val} -> val
      :error -> Map.get(record, Atom.to_string(key))
    end
  end
end
