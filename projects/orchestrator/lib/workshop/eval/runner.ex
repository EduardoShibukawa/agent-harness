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
    run_with_repair(t, cmd, false)
  end

  def run_code_mode(t, cmd, _o) do
    if not t[:supports_code_mode] do
      {:error, :not_supported}
    else
      run_with_repair(t, cmd <> " --code-mode", true)
    end
  end

  defp run_with_repair(t, cmd, code_mode) do
    w =
      Path.join([
        System.tmp_dir!(),
        "ev_#{t.name}_#{if(code_mode, do: "cm_")}_#{:rand.bytes(4) |> Base.encode16(case: :lower)}"
      ])

    File.mkdir_p!(w)
    File.cp_r!(t.starter_path, w)
    File.write!(Path.join([w, "PROMPT.md"]), t.prompt)

    IO.puts(:stderr, "[eval] task=#{t.name} code_mode=#{code_mode} workdir=#{w}")
    # First attempt
    s = System.monotonic_time(:millisecond)
    run_agent(cmd, w)
    ms = System.monotonic_time(:millisecond) - s
    suite_result = run_suite(t.hidden_suite_path, w)

    pass_at_1 = suite_result.failed == 0

    # Repair round if first attempt failed
    {pass_at_repair, attempts, ms} =
      if not pass_at_1 do
        # Write repair context
        File.write!(
          Path.join([w, "REPAIR.md"]),
          "First attempt failed. Suite output:\n#{suite_result.output}\n\nFix the implementation and re-run."
        )

        # Hidden suite was already removed by first run_suite; ensure it's gone
        suite_path = Path.join([w, "hidden_suite.exs"])
        if File.exists?(suite_path), do: File.rm!(suite_path)

        # Re-run agent
        s2 = System.monotonic_time(:millisecond)
        run_agent(cmd, w)
        ms = ms + (System.monotonic_time(:millisecond) - s2)

        # Run suite again
        repair_result = run_suite(t.hidden_suite_path, w)
        {repair_result.failed == 0, 2, ms}
      else
        {true, 1, ms}
      end

    %{
      pass_at_1: pass_at_1,
      pass_at_repair: pass_at_repair,
      attempts: attempts,
      tokens: nil,
      wall_ms: ms
    }
  end

  defp run_agent(cmd, w) do
    test_root = System.get_env("TEST_ROOT")
    env = if test_root, do: [{"TEST_ROOT", test_root}], else: []
    agent_timeout = System.get_env("EVAL_AGENT_TIMEOUT") || "300"
    wrapped = "timeout " <> agent_timeout <> " sh -c " <> shell_quote(cmd)
    IO.puts(:stderr, "[eval] running agent")
    {out, code} = System.cmd("sh", ["-c", wrapped], cd: w, stderr_to_stdout: true, env: env)
    IO.puts(:stderr, "[eval] agent exited code=#{code}")
    {out, code}
  end

  defp shell_quote(s) do
    "'" <> String.replace(s, "'", "'\\''") <> "'"
  end

  defp run_suite(sp, w) do
    # Copy hidden suite to workdir
    suite_dest = Path.join([w, "hidden_suite.exs"])
    File.cp!(sp, suite_dest)

    # Run from project root so workshop application is available
    # Pass workdir as env var so hidden suite can load agent's solution
    project_root = find_project_root()

    IO.puts(:stderr, "[eval] running hidden suite")

    {output, code} =
      System.cmd(
        "sh",
        [
          "-c",
          "timeout " <>
            (System.get_env("EVAL_SUITE_TIMEOUT") || "180") <> " mix run " <> suite_dest
        ],
        cd: project_root,
        stderr_to_stdout: true,
        env: [{"EVAL_WORKDIR", w}]
      )

    IO.puts(:stderr, "[eval] suite exited code=#{code}")

    File.rm!(suite_dest)

    result = %{failed: if(code == 0, do: 0, else: 1), output: output}

    result
  end

  defp find_project_root do
    find_project_root(File.cwd!())
  end

  defp find_project_root(dir) do
    if File.exists?(Path.join([dir, "mix.exs"])) do
      dir
    else
      parent = Path.dirname(dir)

      if parent == dir do
        dir
      else
        find_project_root(parent)
      end
    end
  end
end
