defmodule Mix.Tasks.Workshop.Goal do
  use Mix.Task

  @shortdoc "Run a goal with the built-in agent until verification passes"

  @max_consecutive_errors 2

  @system_prompt_addition """
  You run inside a goal loop. The loop keeps running turns until the goal is proven complete.
  When and only when the goal is fully complete and verified, reply with a final message whose
  last non-empty line is exactly:
  DONE
  A line merely containing the word DONE (for example "NOT DONE" or "done yet?") does NOT count.
  """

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
          verify: :string,
          resume: :boolean
        ]
      )

    workdir = Keyword.get(opts, :workdir, File.cwd!())
    model = Keyword.get(opts, :model, "openai/gpt-4o-mini")
    verify = Keyword.get(opts, :verify)
    curl = System.get_env("WORKSHOP_CURL")

    {:ok, _} = Application.ensure_all_started(:workshop)
    Workshop.Extensions.load(Path.join(workdir, "extensions"))

    if Keyword.get(opts, :resume, false) do
      resume(workdir, model, verify, Keyword.get(opts, :max_turns), curl)
    else
      start(goal_from(opts), workdir, model, Keyword.get(opts, :max_turns, 5), verify, curl)
    end
  end

  defp goal_from(opts), do: Keyword.get(opts, :goal, "Complete the task")

  defp resume(workdir, model, verify, max_turns_opt, curl) do
    case Workshop.Goal.read_state(workdir) do
      {:ok, state} ->
        goal = Map.get(state, "goal", "Complete the task")
        # --max-turns on resume extends the limit; the verifier command is reused
        # from the persisted state when not given again on the command line.
        max_turns = max_turns_opt || Map.get(state, "max_turns", 5)
        verify = verify || Map.get(state, "verify")
        next_turn = Map.get(state, "turn", 0) + 1
        metrics = Map.get(state, "metrics", %{})
        verify_exit = Map.get(state, "verify_exit")
        verify_tail = Map.get(state, "verify_tail")

        recap =
          "Resuming after a pause. Goal: #{goal}\n" <>
            "Last verify exit: #{inspect(verify_exit)}\n" <>
            "Last verify output:\n#{verify_tail || "(none)"}\n" <>
            "Pick up from where the previous run left off."

        IO.puts("--- Resuming at turn #{next_turn} ---")

        run_loop(
          [
            %{
              "role" => "system",
              "content" => Workshop.Agent.system_prompt() <> "\n" <> @system_prompt_addition
            },
            %{
              "role" => "user",
              "content" =>
                "Goal: #{goal}\nWork until the goal is verified. End with DONE only when complete."
            },
            %{"role" => "user", "content" => recap}
          ],
          workdir,
          model,
          max_turns,
          verify,
          curl,
          next_turn,
          goal,
          metrics
        )

      :error ->
        Mix.raise("Cannot resume: no valid goal state at #{Workshop.Goal.state_path(workdir)}")
    end
  end

  defp start(goal, workdir, model, max_turns, verify, curl) do
    write_goal_state(workdir, %{
      "goal" => goal,
      "turn" => 0,
      "max_turns" => max_turns,
      "status" => "running",
      "verify" => verify,
      "verify_exit" => nil,
      "verify_tail" => nil,
      "metrics" => initial_metrics()
    })

    messages = [
      %{
        "role" => "system",
        "content" => Workshop.Agent.system_prompt() <> "\n" <> @system_prompt_addition
      },
      %{
        "role" => "user",
        "content" =>
          "Goal: #{goal}\nWork until the goal is verified. End with DONE only when complete."
      }
    ]

    run_loop(messages, workdir, model, max_turns, verify, curl, 1, goal, initial_metrics())
  end

  defp run_loop(_messages, workdir, _model, max_turns, verify, _curl, turn, goal, metrics)
       when turn > max_turns do
    IO.puts("Reached max turns (#{max_turns}). Goal incomplete.")

    # Persist the terminal state: the last state written is the last turn's,
    # but its status must be "incomplete", keeping the last verify result.
    case Workshop.Goal.read_state(workdir) do
      {:ok, state} ->
        write_goal_state(workdir, Map.put(state, "status", "incomplete"))

      :error ->
        write_goal_state(workdir, %{
          "goal" => goal,
          "turn" => max_turns,
          "max_turns" => max_turns,
          "status" => "incomplete",
          "verify" => verify,
          "verify_exit" => nil,
          "verify_tail" => nil,
          "metrics" => metrics
        })
    end

    Mix.raise("Goal incomplete after max turns")
  end

  defp run_loop(messages, workdir, model, max_turns, verify, curl, turn, goal, metrics) do
    IO.puts("--- Turn #{turn} ---")
    started = System.monotonic_time(:millisecond)

    agent_opts = [workdir: workdir, model: model]
    agent_opts = if curl, do: Keyword.put(agent_opts, :curl, curl), else: agent_opts

    case Workshop.Agent.turn(messages, agent_opts) do
      {:ok, final, new_msgs} ->
        IO.puts(final)
        elapsed = System.monotonic_time(:millisecond) - started

        {complete?, verify_exit, verify_tail} =
          Workshop.Goal.completion?(final, verify, workdir)

        metrics =
          metrics
          |> Map.put("turns", turn)
          |> Map.put("wall_time_ms", elapsed)
          |> Map.put("consecutive_errors", 0)
          |> update_in(["errors"], fn es -> es || [] end)
          |> append_turn_metrics(elapsed)

        {metrics, top_verify_exit} =
          if verify_exit != nil do
            {
              metrics
              |> update_in(["verify_exits"], fn es -> (es || []) ++ [verify_exit] end)
              |> Map.put("verify_exit", verify_exit),
              verify_exit
            }
          else
            # keep the last verifier exit/tail from a previous turn
            {metrics, Map.get(metrics, "verify_exit")}
          end

        write_goal_state(workdir, %{
          "goal" => goal,
          "turn" => turn,
          "max_turns" => max_turns,
          "status" => if(complete?, do: "complete", else: "running"),
          "verify" => verify,
          "verify_exit" => top_verify_exit,
          "verify_tail" => verify_tail,
          "metrics" => metrics
        })

        if complete? do
          IO.puts("Goal complete.")
        else
          feedback = Workshop.Goal.build_feedback(verify_exit, verify_tail)
          messages = new_msgs ++ [%{"role" => "user", "content" => feedback}]
          run_loop(messages, workdir, model, max_turns, verify, curl, turn + 1, goal, metrics)
        end

      {:error, reason} ->
        elapsed = System.monotonic_time(:millisecond) - started

        error_kind =
          case reason do
            %{kind: kind} when is_atom(kind) -> kind
            _ -> :unknown
          end

        status_code =
          case reason do
            %{status: status} when is_integer(status) -> status
            _ -> nil
          end

        # One clear line per error
        kind_label =
          case error_kind do
            :rate_limited -> "rate limited"
            :auth -> "auth"
            :not_found -> "not found"
            :transport -> "transport"
            :step_limit -> "step limit"
            :no_answer -> "no answer"
            :unknown -> "unknown error"
          end

        status_text = if(status_code, do: "(HTTP #{status_code})", else: "")
        IO.puts("turn #{turn}: provider #{kind_label} #{status_text}")

        error_entry = %{"turn" => turn, "kind" => error_kind, "reason" => inspect(reason)}

        error_entry =
          if status_code do
            Map.put(error_entry, "status", status_code)
          else
            error_entry
          end

        # :rate_limited and :auth do NOT count toward consecutive-error abort;
        # but a repeated :auth stops immediately (bad key won't fix itself).
        prev_was_auth =
          case List.last(Map.get(metrics, "errors", [])) do
            %{"kind" => :auth} -> true
            _ -> false
          end

        consecutive_errors =
          cond do
            error_kind == :auth and prev_was_auth ->
              # force immediate abort
              @max_consecutive_errors

            error_kind in [:rate_limited, :auth] ->
              Map.get(metrics, "consecutive_errors", 0)

            true ->
              Map.get(metrics, "consecutive_errors", 0) + 1
          end

        metrics =
          metrics
          |> Map.put("turns", turn)
          |> Map.put("wall_time_ms", elapsed)
          |> Map.put("consecutive_errors", consecutive_errors)
          |> update_in(["errors"], fn es ->
            (es || []) ++ [error_entry]
          end)
          |> append_turn_metrics(elapsed)

        status = if(consecutive_errors >= @max_consecutive_errors, do: "error", else: "running")

        write_goal_state(workdir, %{
          "goal" => goal,
          "turn" => turn,
          "max_turns" => max_turns,
          "status" => status,
          "verify" => verify,
          "verify_exit" => Map.get(metrics, "verify_exit"),
          "verify_tail" => inspect(reason),
          "metrics" => metrics
        })

        if status == "error" do
          Mix.raise("Goal agent error after #{@max_consecutive_errors} consecutive errors")
        else
          feedback = Workshop.Goal.build_error_feedback(reason)

          new_messages =
            if feedback do
              messages ++ [%{"role" => "user", "content" => feedback}]
            else
              messages
            end

          run_loop(new_messages, workdir, model, max_turns, verify, curl, turn + 1, goal, metrics)
        end
    end
  end

  # Workshop.Agent.turn/2 exposes neither tool calls nor token usage, so "tool_calls"/"tokens" stay empty lists.
  defp append_turn_metrics(metrics, elapsed) do
    metrics
    |> update_in(["turn_ms"], fn ts -> (ts || []) ++ [elapsed] end)
    |> Map.put_new("tool_calls", [])
    |> Map.put_new("tokens", [])
  end

  defp initial_metrics do
    %{"turns" => 0, "turn_ms" => [], "verify_exits" => [], "consecutive_errors" => 0}
  end

  defp write_goal_state(workdir, state) do
    dir = Path.join(workdir, ".storage")
    File.mkdir_p!(dir)
    File.write!(Workshop.Goal.state_path(workdir), JSON.encode!(state))
  end
end
