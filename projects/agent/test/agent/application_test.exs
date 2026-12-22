defmodule Agent.ApplicationTest do
  use ExUnit.Case, async: true

  # SPEC-H73:AC-1 — standalone Mix app with zero dependency on hkit or Workshop.
  test "application starts and the supervisor is alive" do
    assert Process.whereis(Agent.Supervisor) != nil
  end

  test "mix.exs declares no path dependency on hkit or Workshop" do
    mix_exs = File.read!(Path.join(__DIR__, "../../mix.exs"))

    # The app is named :workshop_agent; only dependency tuples matter here.
    refute mix_exs =~ "{:hkit"
    refute mix_exs =~ "path:"
  end
end
