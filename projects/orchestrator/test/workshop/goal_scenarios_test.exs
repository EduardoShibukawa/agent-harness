defmodule Workshop.GoalScenariosTest do
  @moduledoc """
  Real-run scenarios for `mix workshop.goal` (SPEC-H71) using a fake model.
  Ported from test/scenarios/goal_scenarios.sh. Excluded by default
  (`@moduletag :scenario`); run with `mix test --only scenario` or
  `mise run workshop:scenarios`.
  """
  use ExUnit.Case, async: false

  @moduletag :scenario

  @orchestrator Path.expand("../..", __DIR__)

  defp tmp_dir do
    dir = Path.join(System.tmp_dir!(), "goal_scenario_test-#{System.unique_integer([:positive])}")
    File.mkdir_p!(dir)
    {_, 0} = System.cmd("git", ["init", "-q"], cd: dir)
    dir
  end

  # Fake curl for goal-loop verification: ignores args, returns a canned chat
  # completion whose content is $FAKE_ANSWER (default "NOT DONE"). Written as a
  # real executable elixir script at runtime and passed via WORKSHOP_CURL.
  defp fake_curl(dir) do
    path = Path.join(dir, "fake_curl.exs")

    File.write!(path, """
    #!/usr/bin/env elixir
    answer = System.get_env("FAKE_ANSWER", "NOT DONE")
    IO.puts(
      ~s|{"choices":[{"index":0,"finish_reason":"stop","message":{"role":"assistant","content":"#\{answer}"}}],"usage":{"prompt_tokens":10,"completion_tokens":2,"total_tokens":12}}|
    )
    """)

    File.chmod!(path, 0o755)
    path
  end

  defp run_goal(workdir, args, answer) do
    base =
      System.get_env()
      |> Enum.reject(fn {key, _} -> key in ["WORKSHOP_CURL", "FAKE_ANSWER", "MIX_ENV"] end)

    {output, exit_code} =
      System.cmd("mix", ["workshop.goal" | args],
        cd: @orchestrator,
        env:
          base ++
            [
              {"WORKSHOP_CURL", fake_curl(workdir)},
              {"FAKE_ANSWER", answer},
              {"MIX_ENV", "test"}
            ],
        stderr_to_stdout: true
      )

    {output, exit_code}
  end

  defp goal_json(workdir) do
    workdir
    |> Path.join(".storage/goal.json")
    |> File.read!()
    |> JSON.decode!()
  end

  test "a) max turns without DONE ends status=incomplete at turn 2" do
    wd = tmp_dir()

    {_out, _code} =
      run_goal(wd, ["--goal", "say hi", "--workdir", wd, "--max-turns", "2"], "NOT DONE")

    state = goal_json(wd)
    assert state["status"] == "incomplete"
    assert state["turn"] == 2

    # per-turn elapsed milliseconds: one entry per turn
    turn_ms = get_in(state, ["metrics", "turn_ms"])
    assert is_list(turn_ms)
    assert length(turn_ms) == 2
    assert Enum.all?(turn_ms, &is_integer/1)

    # token usage from the fake server (10 + 2 per call), summed over both turns
    assert get_in(state, ["metrics", "prompt_tokens"]) == 20
    assert get_in(state, ["metrics", "completion_tokens"]) == 4
    assert get_in(state, ["metrics", "total_tokens"]) == 24
    assert get_in(state, ["metrics", "tokens"]) == [12, 12]
  end

  test "b) failing verifier keeps status=incomplete and verify_exit=1" do
    wd = tmp_dir()

    {_out, _code} =
      run_goal(
        wd,
        [
          "--goal",
          "make ok.txt",
          "--workdir",
          wd,
          "--max-turns",
          "2",
          "--verify",
          "test -f ok.txt"
        ],
        "DONE"
      )

    state = goal_json(wd)
    assert state["status"] == "incomplete"
    assert state["verify_exit"] == 1

    # the last verifier output tail must survive the max-turns stop
    assert is_binary(state["verify_tail"])

    # per-turn elapsed milliseconds: one entry per turn
    turn_ms = get_in(state, ["metrics", "turn_ms"])
    assert is_list(turn_ms)
    assert length(turn_ms) == state["turn"]
  end

  test "c) --resume --max-turns 4 after fixing completes with verify_exit=0" do
    wd = tmp_dir()

    # Precondition: same as scenario b) — a failed run with the verifier persisted.
    {_out, _code} =
      run_goal(
        wd,
        [
          "--goal",
          "make ok.txt",
          "--workdir",
          wd,
          "--max-turns",
          "2",
          "--verify",
          "test -f ok.txt"
        ],
        "DONE"
      )

    File.write!(Path.join(wd, "ok.txt"), "")
    {_out, _code} = run_goal(wd, ["--resume", "--max-turns", "4", "--workdir", wd], "DONE")

    state = goal_json(wd)
    assert state["status"] == "complete"
    assert state["verify_exit"] == 0
  end

  test "d) 'I am DONE with nothing' does not count as DONE and exits non-zero" do
    wd = tmp_dir()

    {_out, exit_code} =
      run_goal(wd, ["--goal", "x", "--workdir", wd, "--max-turns", "1"], "I am DONE with nothing")

    refute exit_code == 0
  end
end
