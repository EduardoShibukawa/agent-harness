defmodule Workshop.Agent.ExternalTest do
  use ExUnit.Case

  alias Workshop.Agent.External

  # SPEC-H68:AC-5
  test "runs a simple command and returns output" do
    tmp = System.tmp_dir!()
    dir = Path.join(tmp, "ext_test_#{:rand.uniform()}")
    File.mkdir_p!(dir)

    assert {:ok, result} = External.run(dir, command: "echo", args: ["hello"], timeout_ms: 5_000)
    assert result.output =~ "hello"
    assert result.exit_code == 0
    assert is_binary(result.trace_id)
  end

  test "returns error on non-zero exit" do
    tmp = System.tmp_dir!()
    dir = Path.join(tmp, "ext_test_#{:rand.uniform()}")
    File.mkdir_p!(dir)

    assert {:error, {:exit, code, _}} = External.run(dir, command: "false", timeout_ms: 5_000)
    assert code != 0
  end
end
