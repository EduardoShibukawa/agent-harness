defmodule Workshop.AgentTest do
  use ExUnit.Case

  setup do
    dir = System.tmp_dir!() |> Path.join("agent_test_\#{:rand.uniform(100_000)}")
    File.mkdir_p!(dir)
    File.write!(Path.join(dir, "PROMPT.md"), "Say hello")
    on_exit(fn -> File.rm_rf!(dir) end)
    {:ok, dir: dir}
  end

  # SPEC-H68:AC-1 SPEC-H68:AC-2 SPEC-H68:AC-3 SPEC-H68:AC-4
  test "run_task writes agent_output.md using fake curl", %{dir: dir} do
    fake = Path.join(dir, "fake_curl.sh")

    File.write!(fake, """
    #!/bin/sh
    cat <<'JSON'
    {"choices":[{"message":{"content":"Hello from agent"}}]}
    JSON
    """)

    File.chmod!(fake, 0o755)

    assert {:ok, out} = Workshop.Agent.run_task(dir, curl: fake, key: "test-key")
    assert File.read!(out) == "Hello from agent"
  end

  test "chat returns structured error on bad response", %{dir: _dir} do
    fake = Path.join(System.tmp_dir!(), "fake_curl_bad.sh")

    File.write!(
      fake,
      """
      #!/bin/sh
      echo '{"error":{"message":"nope"}}'
      """
    )

    File.chmod!(fake, 0o755)

    assert {:error, %{kind: :transport, message: "nope", status: nil}} =
             Workshop.Agent.chat(
               [%{role: "user", content: "hi"}],
               curl: fake,
               model: "openrouter/openai/gpt-4o-mini",
               key: "test-key"
             )
  end

  test "chat returns structured rate-limited error for HTTP 429", %{dir: _dir} do
    fake = Path.join(System.tmp_dir!(), "fake_curl_429.sh")

    File.write!(
      fake,
      """
      #!/bin/sh
      echo '429'
      echo '{"error":{"message":"rate limited"}}'
      """
    )

    File.chmod!(fake, 0o755)

    assert {:error, %{kind: :rate_limited, status: 429}} =
             Workshop.Agent.chat(
               [%{role: "user", content: "hi"}],
               curl: fake,
               model: "openrouter/openai/gpt-4o-mini",
               key: "test-key"
             )
  end

  test "chat returns structured auth error for HTTP 401", %{dir: _dir} do
    fake = Path.join(System.tmp_dir!(), "fake_curl_401.sh")

    File.write!(
      fake,
      """
      #!/bin/sh
      echo '401'
      echo '{"error":{"message":"bad key"}}'
      """
    )

    File.chmod!(fake, 0o755)

    assert {:error, %{kind: :auth, status: 401}} =
             Workshop.Agent.chat(
               [%{role: "user", content: "hi"}],
               curl: fake,
               model: "openrouter/openai/gpt-4o-mini",
               key: "test-key"
             )
  end

  test "chat returns structured not_found error for HTTP 404 with non-JSON body (no crash)", %{
    dir: _dir
  } do
    fake = Path.join(System.tmp_dir!(), "fake_curl_404_text.exs")

    File.write!(
      fake,
      """
      #!/usr/bin/env elixir
      IO.puts("404 page not found")
      """
    )

    File.chmod!(fake, 0o755)

    assert {:error, %{kind: :not_found, status: 404}} =
             Workshop.Agent.chat(
               [%{role: "user", content: "hi"}],
               curl: fake,
               model: "openrouter/openai/gpt-4o-mini",
               key: "test-key"
             )
  end

  test "chat returns structured auth error for HTTP 401 with non-JSON body", %{dir: _dir} do
    fake = Path.join(System.tmp_dir!(), "fake_curl_401_text.exs")

    File.write!(
      fake,
      """
      #!/usr/bin/env elixir
      IO.puts("401")
      IO.puts("Unauthorized")
      """
    )

    File.chmod!(fake, 0o755)

    assert {:error, %{kind: :auth, status: 401}} =
             Workshop.Agent.chat(
               [%{role: "user", content: "hi"}],
               curl: fake,
               model: "openrouter/openai/gpt-4o-mini",
               key: "test-key"
             )
  end

  test "URL built from provider base when only key is in env", %{dir: _dir} do
    argv_path = Path.join(System.tmp_dir!(), "curl_argv_\#{:rand.uniform(1_000_000)}.txt")
    fake = Path.join(System.tmp_dir!(), "fake_curl_capture_\#{:rand.uniform(1_000_000)}.sh")

    File.write!(
      fake,
      """
      #!/bin/sh
      echo "$@" > "${CURL_ARGV_PATH}"
      echo "200"
      echo '{"choices":[{"message":{"content":"ok"}}]}'
      """
    )

    File.chmod!(fake, 0o755)

    System.put_env("OPENAI_API_KEY", "env-key")
    System.delete_env("OPENAI_API_BASE")
    System.put_env("CURL_ARGV_PATH", argv_path)
    on_exit(fn -> System.delete_env("OPENAI_API_KEY") end)
    on_exit(fn -> System.delete_env("CURL_ARGV_PATH") end)
    on_exit(fn -> File.rm(argv_path) end)
    on_exit(fn -> File.rm(fake) end)

    Workshop.Agent.chat(
      [%{role: "user", content: "hi"}],
      curl: fake,
      model: "nvidia/nemotron"
    )

    argv = File.read!(argv_path)
    assert String.contains?(argv, "https://integrate.api.nvidia.com/v1/chat/completions")
  end
end
