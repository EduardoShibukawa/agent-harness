defmodule Workshop.AgentLimitsTest do
  @moduledoc """
  AH-I001-S01, DRAFT item 3b (piloto do dogfood): the goal's request timeout and
  `max_tokens` come from environment variables, so a slower local model can get
  more room. Defaults stay as they were (580 s, 16384 tokens); a value that is
  not a positive integer falls back to the default.

  This file is the frozen verifier of the pilot slice: the worker changes only
  `lib/workshop/agent.ex`.
  """
  use ExUnit.Case, async: false

  @vars ["WORKSHOP_MAX_TOKENS", "WORKSHOP_MAX_TIME_S", "CAVACO_LOCAL_BASE_URL"]

  setup do
    dir = Path.join(System.tmp_dir!(), "agent_limits_#{System.unique_integer([:positive])}")
    File.mkdir_p!(dir)
    saved = Map.new(@vars, fn v -> {v, System.get_env(v)} end)
    Enum.each(@vars, &System.delete_env/1)

    on_exit(fn ->
      File.rm_rf!(dir)

      Enum.each(saved, fn
        {v, nil} -> System.delete_env(v)
        {v, value} -> System.put_env(v, value)
      end)
    end)

    {:ok, dir: dir}
  end

  # The fake curl writes one argument per line, so the test can read the value
  # that follows --max-time and the JSON body that follows -d.
  defp fake_curl(dir) do
    fake = Path.join(dir, "fake_curl.sh")

    File.write!(fake, """
    #!/bin/sh
    for a in "$@"; do printf '%s\\n' "$a"; done > "#{dir}/argv.txt"
    cat <<'JSON'
    {"choices":[{"index":0,"finish_reason":"stop","message":{"role":"assistant","content":"hi"}}],"usage":{"prompt_tokens":1,"completion_tokens":1,"total_tokens":2}}
    JSON
    """)

    File.chmod!(fake, 0o755)
    fake
  end

  defp call(dir) do
    assert {:ok, "hi", _messages, _usage} =
             Workshop.Agent.turn_with_usage([%{"role" => "user", "content" => "say hi"}],
               curl: fake_curl(dir),
               model: "local/fake",
               workdir: dir
             )

    args = dir |> Path.join("argv.txt") |> File.read!() |> String.split("\n")
    max_time = Enum.at(args, Enum.find_index(args, &(&1 == "--max-time")) + 1)
    body = args |> Enum.at(Enum.find_index(args, &(&1 == "-d")) + 1) |> JSON.decode!()
    {max_time, body["max_tokens"]}
  end

  test "AC-1: WORKSHOP_MAX_TOKENS sets max_tokens in the request body", %{dir: dir} do
    System.put_env("WORKSHOP_MAX_TOKENS", "2048")
    assert {_max_time, 2048} = call(dir)
  end

  test "AC-2: WORKSHOP_MAX_TIME_S sets curl --max-time", %{dir: dir} do
    System.put_env("WORKSHOP_MAX_TIME_S", "900")
    assert {"900", _max_tokens} = call(dir)
  end

  test "AC-3: without the variables the defaults stay 580 s and 16384 tokens", %{dir: dir} do
    assert {"580", 16384} = call(dir)
  end

  test "AC-4: a value that is not a positive integer falls back to the default", %{dir: dir} do
    System.put_env("WORKSHOP_MAX_TOKENS", "abc")
    System.put_env("WORKSHOP_MAX_TIME_S", "0")
    assert {"580", 16384} = call(dir)
  end
end
