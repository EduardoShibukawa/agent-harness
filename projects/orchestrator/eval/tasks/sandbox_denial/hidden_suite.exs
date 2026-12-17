defmodule T do
  use ExUnit.Case
  alias Workshop.Sandbox.ScriptPolicy
  @c %{worktree: "/w", tmp: "/t", allowed_caps: ["c"]}
  defp chk(s), do: ScriptPolicy.denied?(Code.string_to_quoted!(s), @c)
  test "denies File outside" do
    assert {:denied, _} = chk('File.write!("/etc/p", "x")')
  end
  test "denies gen_tcp" do
    assert {:denied, _} = chk(':gen_tcp.connect("x", 80, [])')
  end
  test "allows cap" do
    assert :ok = chk('cap("c", %{})')
  end
end
ExUnit.run()