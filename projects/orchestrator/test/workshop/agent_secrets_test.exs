defmodule Workshop.AgentSecretsTest do
  use ExUnit.Case

  # SPEC-H68:AC-x — upstream error bodies containing a secret key are redacted
  # and the key never leaks into the returned error or the log output.
  # SPEC-H68:AC-x — upstream error bodies containing a secret key are redacted
  # and the key never leaks into the returned error or the log output.
  test "upstream error body is redacted, key never leaks in error or logs" do
    arbitrary_key = "zz-ARBITRARY-SECRET-123456"

    dir = System.tmp_dir!() |> Path.join("agent_secrets_#{:rand.uniform(1_000_000)}")
    File.mkdir_p!(dir)

    fake = Path.join(dir, "fake_curl.exs")

    File.write!(
      fake,
      """
      #!/usr/bin/env elixir
      IO.puts("{\"error\":{\"message\":\"Upstream failure. #{arbitrary_key}\"}}")
      System.halt(1)
      """
    )

    File.chmod!(fake, 0o755)

    System.put_env("OPENAI_API_KEY", arbitrary_key)

    try do
      assert {:error, reason} =
               Workshop.Agent.chat([%{role: "user", content: "hi"}], curl: fake)

      # reason is now a structured error map: %{kind: ..., status: ..., message: ...}
      error_message = reason.message
      refute error_message =~ arbitrary_key

      logs =
        ExUnit.CaptureLog.capture_log(fn ->
          Workshop.Agent.chat([%{role: "user", content: "hi"}], curl: fake)
        end)

      refute logs =~ arbitrary_key
    after
      System.delete_env("OPENAI_API_KEY")
      File.rm_rf!(dir)
    end
  end
end
