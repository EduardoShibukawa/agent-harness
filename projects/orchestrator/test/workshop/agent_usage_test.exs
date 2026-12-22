defmodule Workshop.AgentUsageTest do
  @moduledoc """
  `Workshop.Agent.turn_with_usage/2` on a `local/...` model (AH-I001-S01): the
  provider prefix selects the loopback server, no key is read, and the turn's
  token usage comes back for the goal metrics.
  """
  use ExUnit.Case, async: false

  setup do
    dir = Path.join(System.tmp_dir!(), "agent_usage_#{System.unique_integer([:positive])}")
    File.mkdir_p!(dir)
    saved = System.get_env("CAVACO_LOCAL_BASE_URL")
    System.delete_env("CAVACO_LOCAL_BASE_URL")

    on_exit(fn ->
      File.rm_rf!(dir)
      if saved, do: System.put_env("CAVACO_LOCAL_BASE_URL", saved)
    end)

    {:ok, dir: dir}
  end

  # The fake curl records its argv so the test can see which host was called.
  defp fake_curl(dir) do
    fake = Path.join(dir, "fake_curl.sh")

    File.write!(fake, """
    #!/bin/sh
    echo "$@" > "#{dir}/argv.txt"
    cat <<'JSON'
    {"choices":[{"index":0,"finish_reason":"stop","message":{"role":"assistant","content":"hi"}}],"usage":{"prompt_tokens":7,"completion_tokens":3,"total_tokens":10}}
    JSON
    """)

    File.chmod!(fake, 0o755)
    fake
  end

  test "a local model is served from loopback and reports the turn's token usage", %{dir: dir} do
    messages = [%{"role" => "user", "content" => "say hi"}]

    assert {:ok, "hi", _new_messages, usage} =
             Workshop.Agent.turn_with_usage(messages,
               curl: fake_curl(dir),
               model: "local/fake",
               workdir: dir
             )

    assert usage["prompt_tokens"] == 7
    assert usage["completion_tokens"] == 3
    assert usage["total_tokens"] == 10

    argv = File.read!(Path.join(dir, "argv.txt"))
    assert argv =~ "http://127.0.0.1:8000/v1/chat/completions"
    assert argv =~ ~s("model":"fake")
  end

  test "turn/2 keeps its three-element result", %{dir: dir} do
    assert {:ok, "hi", _} =
             Workshop.Agent.turn([%{"role" => "user", "content" => "say hi"}],
               curl: fake_curl(dir),
               model: "local/fake",
               workdir: dir
             )
  end
end
