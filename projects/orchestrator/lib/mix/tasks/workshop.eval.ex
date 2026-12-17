defmodule Mix.Tasks.Workshop.Eval do
  use Mix.Task
  @requirements ["app.start"]
  @shortdoc "Run an eval task against an agent and record results"
  alias Workshop.Eval.{Runner, Recorder}

  def run(args) do
    o = parse(args)

    t =
      o[:task] ||
        (
          IO.puts("ERROR: --task required")
          System.halt(2)
        )

    a =
      o[:agent] ||
        (
          IO.puts("ERROR: --agent required")
          System.halt(2)
        )

    m = o[:model] || "unknown"
    p = o[:profile] || "default"
    r = o[:role] || "implementer"

    tk = Runner.load_task(t)
    sc = Runner.run_single_call(tk, a, o)
    cm = if tk.supports_code_mode, do: Runner.run_code_mode(tk, a, o), else: nil
    rat = if cm && sc[:tokens] > 0 && cm[:tokens] > 0, do: cm[:tokens] / sc[:tokens], else: nil

    rec = %{
      task: t,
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
  end

  defp parse(args) do
    {o, _, _} =
      OptionParser.parse(args,
        switches: [
          task: :string,
          agent: :string,
          model: :string,
          profile: :string,
          role: :string,
          "single-call-only": :boolean,
          "code-mode-only": :boolean
        ],
        strict: [task: :string, agent: :string, model: :string, profile: :string, role: :string]
      )

    o
  end
end
