defmodule Workshop.AgentLiveTest do
  # Calls the real OpenAI API with OPENAI_API_KEY and spends credits.
  # Excluded by default (test_helper.exs); run it with
  # `mix test --only openai_live`, or on GitHub with the manual
  # "Workshop live (OpenAI)" workflow.
  use ExUnit.Case

  @moduletag :openai_live

  @base "https://api.openai.com/v1"

  test "chat gets a short answer from the real OpenAI API" do
    key = System.get_env("OPENAI_API_KEY", "")

    if key == "" do
      flunk("OPENAI_API_KEY is empty: set it to run the live OpenAI test")
    end

    assert {:ok, answer} =
             Workshop.Agent.chat(
               [%{role: "user", content: "Reply with exactly one word: pong"}],
               key: key,
               base: System.get_env("OPENAI_API_BASE", @base),
               model: "openai/gpt-4o-mini"
             )

    assert answer =~ ~r/pong/i
  end
end
