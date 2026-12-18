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
end
