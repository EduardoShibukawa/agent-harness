defmodule Workshop.Eval.Runner do
  defp eval_dir, do: Application.get_env(:workshop, :eval_dir, "projects/orchestrator/eval/tasks")

  def load_task(n) do
    d = Path.join([eval_dir(), n])

    %{
      name: n,
      prompt: File.read!(Path.join([d, "prompt.md"])),
      starter_path: Path.join([d, "starter"]),
      hidden_suite_path: Path.join([d, "hidden_suite.exs"]),
      supports_code_mode: File.exists?(Path.join([d, "starter", "script_policy.ex"]))
    }
  end

  def run_single_call(t, cmd, _o) do
    w =
      Path.join([
        System.tmp_dir!(),
        "ev_#{t.name}_#{:rand.bytes(4) |> Base.encode16(case: :lower)}"
      ])

    File.mkdir_p!(w)
    File.cp_r!(t.starter_path, w)
    File.write!(Path.join([w, "PROMPT.md"]), t.prompt)
    s = System.monotonic_time(:millisecond)
    run_agent(cmd, w)
    ms = System.monotonic_time(:millisecond) - s
    p = run_suite(t.hidden_suite_path, w).failed == 0
    %{pass_at_1: p, pass_at_repair: p, attempts: 1, tokens: div(ms, 4), wall_ms: ms}
  end

  def run_code_mode(t, cmd, _o) do
    if not t[:supports_code_mode] do
      {:error, :not_supported}
    else
      w =
        Path.join([
          System.tmp_dir!(),
          "ev_#{t.name}_cm_#{:rand.bytes(4) |> Base.encode16(case: :lower)}"
        ])

      File.mkdir_p!(w)
      File.cp_r!(t.starter_path, w)
      File.write!(Path.join([w, "PROMPT.md"]), t.prompt)
      s = System.monotonic_time(:millisecond)
      run_agent(cmd <> " --code-mode", w)
      ms = System.monotonic_time(:millisecond) - s
      p = run_suite(t.hidden_suite_path, w).failed == 0
      %{pass_at_1: p, pass_at_repair: p, attempts: 1, tokens: div(ms, 4), wall_ms: ms}
    end
  end

  defp run_agent(cmd, w), do: System.cmd("sh", ["-c", cmd], cd: w, stderr_to_stdout: true)

  defp run_suite(sp, w) do
    File.cp!(sp, Path.join([w, "hidden_suite.exs"]))

    {_, c} =
      System.cmd("elixir", [Path.join([w, "hidden_suite.exs"])], cd: w, stderr_to_stdout: true)

    %{failed: if(c == 0, do: 0, else: 1)}
  end
end
