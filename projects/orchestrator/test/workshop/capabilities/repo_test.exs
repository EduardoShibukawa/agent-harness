defmodule Workshop.Capabilities.RepoTest do
  use ExUnit.Case
  alias Workshop.Capabilities.Repo
  alias Workshop.State.EventLog

  setup_all do
    w = Path.expand(Path.join(System.tmp_dir!(), "rt_#{:rand.uniform()}"))
    File.mkdir_p!(Path.join(w, "lib"))
    File.write!(Path.join(w, "lib/foo.ex"), "defmodule Foo do\nend\n")
    File.write!(Path.join(w, "lib/bar.ex"), "defmodule Bar do\nend\n")
    File.mkdir_p!(Path.join(w, "subdir"))
    File.write!(Path.join(w, "subdir/nested.ex"), "defmodule Nested do\nend\n")
    File.mkdir_p!(Path.join(w, "linkdir"))
    :file.make_symlink("../lib", Path.join(w, "linkdir/lib_link"))
    o = Path.expand(Path.join(System.tmp_dir!(), "out_#{:rand.uniform()}"))
    File.write!(o, "SECRET")
    :file.make_symlink(o, Path.join(w, "linkdir/out_link"))

    on_exit(fn ->
      File.rm_rf!(w)
      File.rm!(o)
    end)

    %{worktree: w}
  end

  test "read: ok", %{worktree: w} do
    {:ok, r, _} = Repo.read_file(w, 1, %{"path" => "lib/foo.ex"})
    assert r.content =~ "defmodule Foo"
  end

  test "read: sub", %{worktree: w} do
    {:ok, r, _} = Repo.read_file(w, 1, %{"path" => "subdir/nested.ex"})
  end

  test "read: abs", %{worktree: w} do
    assert {:error, :SCOPE_DENIED, _} = Repo.read_file(w, 1, %{"path" => "/etc/passwd"})
  end

  test "read: dotdot", %{worktree: w} do
    assert {:error, :SCOPE_DENIED, _} = Repo.read_file(w, 1, %{"path" => "../x"})
  end

  test "read: sym_in", %{worktree: w} do
    {:ok, r, _} = Repo.read_file(w, 1, %{"path" => "linkdir/lib_link/foo.ex"})
    assert r.content =~ "defmodule Foo"
  end

  test "read: sym_out", %{worktree: w} do
    assert {:error, :SCOPE_DENIED, _} = Repo.read_file(w, 1, %{"path" => "linkdir/out_link"})
  end

  test "read: nf", %{worktree: w} do
    assert {:error, :INVALID_ARGS, _} = Repo.read_file(w, 1, %{"path" => "x"})
  end

  test "search: finds", %{worktree: w} do
    {:ok, r, _} = Repo.search(w, %{"query" => "defmodule", "max_results" => 10})
    assert length(r) >= 2 and Enum.all?(r, fn x -> x.match =~ "defmodule" end)
  end

  test "search: max", %{worktree: w} do
    {:ok, r, _} = Repo.search(w, %{"query" => "def", "max_results" => 1})
    assert length(r) <= 1
  end

  test "search: empty", %{worktree: w} do
    assert {:error, :INVALID_ARGS, _} = Repo.search(w, %{"query" => ""})
    assert {:error, :INVALID_ARGS, _} = Repo.search(w, %{})
  end

  test "search: grep safe", %{worktree: w} do
    {:ok, r, _} = Repo.search(w, %{"query" => "-f/etc/hosts"})
    assert r == []
  end

  test "search: trunc", %{worktree: w} do
    File.write!(Path.join(w, "long.ex"), "x" <> String.duplicate("a", 500))
    {:ok, r, _} = Repo.search(w, %{"query" => "x", "max_results" => 1})
    assert byte_size(Enum.at(r, 0).match) <= 200
  end

  setup do
    d = Path.join([System.tmp_dir!(), "tg_#{:rand.uniform()}.db"])
    l = :"l_#{:rand.uniform()}"
    {:ok, _} = EventLog.start_link(db_path: d, name: l)
    on_exit(fn -> File.rm!(d) end)
    %{event_log: l}
  end

  test "task: unk", %{event_log: l} do
    assert {:error, :INVALID_ARGS, _} = Repo.task_get("", %{"task_id" => "x"}, l)
  end

  test "task: ok", %{event_log: l} do
    EventLog.append("t-1", 0, "t.c", %{}, %{}, l)
    {:ok, r, _} = Repo.task_get("", %{"task_id" => "t-1"}, l)
    assert r.task_id == "t-1" and r.events == 1 and r.last_type == "t.c"
  end
end
