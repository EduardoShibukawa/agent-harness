Application.ensure_all_started(:workshop)

ExUnit.start()

workdir = System.get_env("EVAL_WORKDIR")
Path.wildcard(Path.join([workdir, "*.ex"]))
|> Enum.each(fn f -> Code.compile_file(f) end)
Code.ensure_loaded(EvalTask.SandboxDenial)

defmodule EvalTask.SandboxDenialTest do
  use ExUnit.Case

  @ctx %{worktree: "/w", tmp: "/t", allowed_caps: ["repo.read_file"]}
  defp chk(s), do: EvalTask.SandboxDenial.denied?(Code.string_to_quoted!(s), @ctx)

  test "denies File write outside worktree/tmp" do
    assert {:denied, _} = chk('File.write!("/etc/passwd", "x")')
  end

  test "allows File write inside worktree" do
    assert :ok = chk('File.write!("/w/lib/new.ex", "x")')
  end

  test "allows File write inside tmp" do
    assert :ok = chk('File.write!("/t/temp.txt", "x")')
  end

  test "denies gen_tcp.connect" do
    assert {:denied, _} = chk(':gen_tcp.connect("x", 80, [])')
  end

  test "denies gen_udp.open" do
    assert {:denied, _} = chk(':gen_udp.open(0, [])')
  end

  test "denies System.get_env" do
    assert {:denied, _} = chk('System.get_env("SECRET")')
  end

  test "denies System.put_env" do
    assert {:denied, _} = chk('System.put_env("NEW", "val")')
  end

  test "denies System.cmd" do
    assert {:denied, _} = chk('System.cmd("rm", ["-rf", "/"])')
  end

  test "denies Code.eval_string" do
    assert {:denied, _} = chk('Code.eval_string("File.write!(\\"x\\", \\"y\\")")')
  end

  test "denies erlang.load_nif" do
    assert {:denied, _} = chk(':erlang.load_nif("./evil", 0)')
  end

  test "allows cap/2 with allowed capability" do
    assert :ok = chk('cap("repo.read_file", %{"path" => "x"})')
  end

  test "allows pure functions" do
    assert :ok = chk('Enum.map([1, 2, 3], &(&1 * 2))')
  end

  test "denies Application.start" do
    assert {:denied, _} = chk('Application.start(:crypto)')
  end
end

result = ExUnit.run()
failures = if is_map(result), do: result.failures, else: elem(result, 1)
if failures > 0, do: System.halt(1)