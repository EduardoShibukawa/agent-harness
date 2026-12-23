defmodule Workshop.AgentLiveTest do
  # The live test calls a real OpenAI-compatible API with OPENAI_API_KEY. The
  # default is NVIDIA's (integrate.api.nvidia.com, the `nvidia` provider in
  # Cavaco.Secrets), the one the owner's key and local config use; set
  # OPENAI_API_BASE and WORKSHOP_LIVE_MODEL for another provider. It is
  # excluded by default (test_helper.exs); run it with
  # `mix test --only openai_live`. On GitHub, the "Workshop live (OpenAI)"
  # workflow runs it on pushes to main that touch the Workshop, or by hand.
  use ExUnit.Case

  @base "https://integrate.api.nvidia.com/v1"
  # NVIDIA retired meta/llama-3.1-8b-instruct on 2026-08-26 (HTTP 410). After
  # the provider prefix, this is the id the repo's pi runners send to NVIDIA
  # (harness/feature_ab/pi_smoke.py).
  @model "nvidia/nvidia/nemotron-3.5-lightning-30b-a3b"

  @tag :openai_live
  test "chat gets a short answer from a real OpenAI-compatible API" do
    key = System.get_env("OPENAI_API_KEY", "")

    if key == "" do
      flunk("OPENAI_API_KEY is empty: set it to run the live test")
    end

    result =
      Workshop.Agent.chat(
        [%{role: "user", content: "Reply with exactly one word: pong"}],
        key: key,
        base: System.get_env("OPENAI_API_BASE", @base),
        model: System.get_env("WORKSHOP_LIVE_MODEL", @model)
      )

    case result do
      {:ok, answer} ->
        assert answer =~ ~r/pong/i

      # The job log is public, and a provider's error can quote part of the key,
      # so only a redacted message reaches it.
      {:error, reason} ->
        flunk("live chat failed: " <> redact(reason, key))
    end
  end

  test "redact hides the key and key-shaped tokens" do
    msg = "Incorrect API key provided: nvapi-8i****AMtR. Key sk-abcdefghijkl; full: secret-123"

    redacted = redact(msg, "secret-123")

    refute redacted =~ "nvapi-8i"
    refute redacted =~ "sk-abcdefghijkl"
    refute redacted =~ "secret-123"
    assert redacted =~ "Incorrect API key provided"
  end

  defp redact(reason, key) do
    text = if is_binary(reason), do: reason, else: inspect(reason)
    text = if key != "", do: String.replace(text, key, "<key>"), else: text
    Regex.replace(~r/\b(?:sk|nvapi|sk-proj|rk)-[A-Za-z0-9_*.-]+/, text, "<key>")
  end
end
