defmodule Mix.Tasks.Workshop.Goal do
  use Mix.Task

  @shortdoc "Run a goal with the built-in agent until verification passes"

  def run(args) do
    args =
      Enum.map(args, fn
        "--max_turns" -> "--max-turns"
        arg -> arg
      end)

    {opts, _, _} =
      OptionParser.parse(args,
        strict: [
          goal: :string,
          workdir: :string,
          model: :string,
          max_turns: :integer,
          verify: :string
        ]
      )

    goal = Keyword.get(opts, :goal, "Complete the task")
    workdir = Keyword.get(opts, :workdir, File.cwd!())
    model = Keyword.get(opts, :model, "openai/gpt-4o-mini")
    max_turns = Keyword.get(opts, :max_turns, 5)
    verify = Keyword.get(opts, :verify)

    {:ok, _} = Application.ensure_all_started(:workshop)
    Workshop.Extensions.load(Path.join(workdir, "extensions"))

    write_goal_state(workdir, %{
      "goal" => goal,
      "turn" => 1,
      "max_turns" => max_turns,
      "status" => "running",
      "verify_exit" => nil,
      "verify_tail" => nil
    })

    messages = [
      %{"role" => "system", "content" => Workshop.Agent.system_prompt()},
      %{
        "role" => "user",
        "content" =>
          "Goal: #{goal}\nWork until the goal is verified. End with DONE only when complete."
      }
    ]

    goal_loop(messages, workdir, model, max_turns, verify, 1, goal)
  end

  defp goal_loop(_messages, workdir, _model, max_turns, _verify, turn, goal)
       when turn > max_turns do
    write_goal_state(workdir, %{
      "goal" => goal,
      "turn" => turn - 1,
      "max_turns" => max_turns,
      "status" => "incomplete",
      "verify_exit" => nil,
      "verify_tail" => nil
    })

    IO.puts("Reached max turns (#{max_turns}). Goal incomplete.")
    Mix.raise("Goal incomplete after max turns")
  end

  defp goal_loop(messages, workdir, model, max_turns, verify, turn, goal) do
    IO.puts("--- Turn #{turn} ---")

    case Workshop.Agent.turn(messages, workdir: workdir, model: model) do
      {:ok, final, new_msgs} ->
        IO.puts(final)

        {complete?, verify_exit, verify_tail} =
          Workshop.Goal.completion?(final, verify, workdir)

        write_goal_state(workdir, %{
          "goal" => goal,
          "turn" => turn,
          "max_turns" => max_turns,
          "status" => if(complete?, do: "complete", else: "running"),
          "verify_exit" => verify_exit,
          "verify_tail" => verify_tail
        })

        if complete? do
          IO.puts("Goal complete.")
        else
          feedback = Workshop.Goal.build_feedback(verify_exit, verify_tail)
          messages = new_msgs ++ [%{"role" => "user", "content" => feedback}]
          goal_loop(messages, workdir, model, max_turns, verify, turn + 1, goal)
        end

      {:error, reason} ->
        IO.puts("Error: #{inspect(reason)}")

        write_goal_state(workdir, %{
          "goal" => goal,
          "turn" => turn,
          "max_turns" => max_turns,
          "status" => "incomplete",
          "verify_exit" => nil,
          "verify_tail" => inspect(reason)
        })

        Mix.raise("Goal agent error")
    end
  end

  defp write_goal_state(workdir, state) do
    dir = Path.join(workdir, ".storage")
    File.mkdir_p!(dir)
    File.write!(Path.join(dir, "goal.json"), JSON.encode!(state))
  end
end
