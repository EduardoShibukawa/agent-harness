defmodule Workshop.AgentTest do
  use ExUnit.Case

  # Pass a key explicitly so the tests never depend on the machine's env,
  # Keychain or Pi/opencode auth: CI has none of them.
  @test_key "test-key-not-a-secret"

  setup do
    dir = System.tmp_dir!() |> Path.join("agent_test_#{:rand.uniform(100_000)}")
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

    assert {:ok, out} = Workshop.Agent.run_task(dir, curl: fake, key: @test_key)
    assert File.read!(out) == "Hello from agent"
  end

  test "chat returns error on bad response", %{dir: _dir} do
    fake = Path.join(System.tmp_dir!(), "fake_curl_bad.sh")
    File.write!(fake, "#!/bin/sh\necho '{\"error\":{\"message\":\"nope\"}}'")
    File.chmod!(fake, 0o755)
    assert {:error, "nope"} =
             Workshop.Agent.chat([%{role: "user", content: "hi"}], curl: fake, key: @test_key)
  end
end
