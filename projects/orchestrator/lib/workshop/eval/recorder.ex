defmodule Workshop.Eval.Recorder do
  @dir ".storage/orchestrator/eval"
  defp root, do: Application.get_env(:workshop, :storage_root, "/tmp/workshop_eval")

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

    wr = Enum.filter(rs, &(&1[:code_mode_tokens_ratio] != nil))
    if length(wr) < 3, do: {:error, :insufficient_data}
    med = Enum.sort(Enum.map(wr, & &1[:code_mode_tokens_ratio])) |> Enum.at(div(length(wr), 2))
    sr = Enum.count(rs, & &1[:pass_at_1]) / length(rs)
    cr = Enum.count(wr, & &1[:pass_at_repair]) / length(wr)
    dec = if med <= 0.70 and cr >= sr - 0.05, do: :keep, else: :drop

    {:ok,
     %{
       task: task,
       median_ratio: med,
       single_call_pass_rate: sr,
       code_mode_pass_rate: cr,
       decision: dec,
       sample_size: length(wr)
     }}
  end
end
