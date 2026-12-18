defmodule Mix.Tasks.Workshop.Eval do
  use Mix.Task
  @requirements ["app.start"]
  @shortdoc "Run an eval task against an agent and record results"
  alias Workshop.Eval.{Runner, Recorder}

  def run(args) do
    o = parse(args)

    a =
      o[:agent] ||
        (
          IO.puts("ERROR: --agent required")
          System.halt(2)
        )

    m = o[:model] || "unknown"
    p = o[:profile] || "default"
    r = o[:role] || "implementer"

    tasks_to_run =
      if o[:task] do
        [o[:task]]
      else
        # Run all 5 tasks
        eval_dir = Application.get_env(:workshop, :eval_dir, "projects/orchestrator/eval/tasks")

        File.ls!(eval_dir)
        |> Enum.filter(&File.dir?(Path.join([eval_dir, &1])))
        |> Enum.filter(fn d -> d != "README.md" end)
      end

    Enum.each(tasks_to_run, fn task ->
      tk = Runner.load_task(task)

      sc = Runner.run_single_call(tk, a, o)

      cm =
        if tk.supports_code_mode,
          do: Runner.run_code_mode(tk, a, o),
          else: {:error, :not_supported}

      rat =
        if cm != {:error, :not_supported} && sc[:tokens] && cm[:tokens],
          do: cm[:tokens] / sc[:tokens],
          else: nil

      rec = %{
        task: task,
        model: m,
        profile: p,
        role: r,
        pass_at_1: sc[:pass_at_1],
        pass_at_repair: sc[:pass_at_repair],
        attempts: sc[:attempts],
        tokens: sc[:tokens],
        wall_ms: sc[:wall_ms],
        code_mode_tokens_ratio: rat
      }

      IO.puts(JSON.encode!(rec))
      Recorder.append(rec)
    end)
  end

  defp parse(args) do
    {o, _, _} =
      OptionParser.parse(args,
        switches: [
          task: :string,
          agent: :string,
          model: :string,
          profile: :string,
          role: :string
        ]
      )

    # Validate required
    if is_nil(o[:agent]) do
      IO.puts("ERROR: --agent required")
      System.halt(2)
    end

    o
  end
end
