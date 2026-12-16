defmodule Workshop.ApplicationTest do
  use ExUnit.Case

  # SPEC-H62:AC-8 — First vertical slice: application starts and supervisor is alive
  test "application starts and supervisor is alive" do
    assert Process.whereis(Workshop.Supervisor) != nil
  end
end
