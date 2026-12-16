defmodule Workshop.Capabilities.RepoTest do
  use ExUnit.Case

  alias Workshop.Capabilities.Repo
  alias Workshop.State.EventLog

  setup_all do
    worktree = Path.expand(Path.join(System.tmp_dir!(), "repo_test_#{:rand.uniform()}"))
    File.mkdir_p!(Path.join(worktree, "lib"))
    File.write!(Path.join(worktree, "lib/foo.ex"), "defmodule Foo do\nend\n")
    File.write!(Path.join(worktree, "lib/bar.ex"), "defmodule Bar do\nend\n")
    File.mkdir_p!(Path.join(worktree, "subdir"))
    File.write!(Path.join(worktree, "subdir/nested.ex"), "defmodule Nested do\nend\n")
    File.mkdir_p!(Path.join(worktree, "linkdir"))

    # File symlink inside worktree (strict rule: NO symlinks at all)
    :file.make_symlink("../lib", Path.join(worktree, "linkdir/lib_link"))

    # Directory symlink pointing OUTSIDE worktree (should be denied)
    outside_dir = Path.expand(Path.join(System.tmp_dir!(), "outside_dir_#{:rand.uniform()}"))
    File.mkdir_p!(outside_dir)
    File.write!(Path.join(outside_dir, "secret.txt"), "TOP-SECRET-CANARY\n")
    :file.make_symlink(outside_dir, Path.join(worktree, "linkdir/outside_link"))

    on_exit(fn ->
      File.rm_rf!(worktree)
      File.rm_rf!(outside_dir)
    end)

    {:ok, worktree: worktree}
  end

  describe "Repo.read_file/3" do
    test "reads file successfully with valid relative path", %{worktree: wt} do
      assert {:ok, result, _} = Repo.read_file(wt, 1, %{"path" => "lib/foo.ex"})
      assert result.content =~ "defmodule Foo"
    end

    test "reads file from subdirectory", %{worktree: wt} do
      assert {:ok, result, _} = Repo.read_file(wt, 1, %{"path" => "subdir/nested.ex"})
      assert result.content =~ "defmodule Nested"
    end

    test "absolute path returns SCOPE_DENIED", %{worktree: wt} do
      assert {:error, :SCOPE_DENIED, "path escapes the worktree"} =
               Repo.read_file(wt, 1, %{"path" => "/etc/passwd"})
    end

    test "path traversal with .. returns SCOPE_DENIED", %{worktree: wt} do
      assert {:error, :SCOPE_DENIED, "path escapes the worktree"} =
               Repo.read_file(wt, 1, %{"path" => "../x"})
    end

    test "file symlink inside worktree returns SCOPE_DENIED (strict rule)", %{worktree: wt} do
      assert {:error, :SCOPE_DENIED, "path escapes the worktree"} =
               Repo.read_file(wt, 1, %{"path" => "linkdir/lib_link/foo.ex"})
    end

    test "directory symlink pointing outside worktree returns SCOPE_DENIED", %{worktree: wt} do
      assert {:error, :SCOPE_DENIED, "path escapes the worktree"} =
               Repo.read_file(wt, 1, %{"path" => "linkdir/outside_link/secret.txt"})
    end

    test "non-existent file returns INVALID_ARGS", %{worktree: wt} do
      assert {:error, :INVALID_ARGS, "file not found"} =
               Repo.read_file(wt, 1, %{"path" => "nonexistent.ex"})
    end

    test "empty path returns INVALID_ARGS", %{worktree: wt} do
      assert {:error, :INVALID_ARGS, "file not found"} = Repo.read_file(wt, 1, %{"path" => ""})
      assert {:error, :INVALID_ARGS, "file not found"} = Repo.read_file(wt, 1, %{})
    end
  end

  describe "Repo.search/2" do
    test "finds literal matches", %{worktree: wt} do
      assert {:ok, results, _} = Repo.search(wt, %{"query" => "defmodule", "max_results" => 10})
      assert length(results) >= 2
      assert Enum.all?(results, fn r -> r.match =~ "defmodule" end)
    end

    test "respects max_results bound", %{worktree: wt} do
      assert {:ok, results, _} = Repo.search(wt, %{"query" => "def", "max_results" => 1})
      assert length(results) <= 1
    end

    test "defaults max_results to 50", %{worktree: wt} do
      assert {:ok, results, _} = Repo.search(wt, %{"query" => "def"})
      assert length(results) <= 50
    end

    test "empty query returns INVALID_ARGS", %{worktree: wt} do
      assert {:error, :INVALID_ARGS, "query is empty"} = Repo.search(wt, %{"query" => ""})
      assert {:error, :INVALID_ARGS, "query is empty"} = Repo.search(wt, %{"query" => "   "})
      assert {:error, :INVALID_ARGS, "query is empty"} = Repo.search(wt, %{})
    end

    test "no matches returns empty list", %{worktree: wt} do
      assert {:ok, [], _} = Repo.search(wt, %{"query" => "nonexistent_xyz_123"})
    end

    test "grep option injection safe (-f treated as literal)", %{worktree: wt} do
      assert {:ok, results, _} = Repo.search(wt, %{"query" => "-f/etc/hosts"})
      assert results == []
    end

    test "match truncated to 200 bytes", %{worktree: wt} do
      File.write!(Path.join(wt, "long.ex"), "x" <> String.duplicate("a", 500))
      assert {:ok, results, _} = Repo.search(wt, %{"query" => "x", "max_results" => 1})
      assert byte_size(Enum.at(results, 0).match) <= 200
    end
  end

  describe "Repo.task_get/3" do
    setup do
      db = Path.join([System.tmp_dir!(), "tg_#{:rand.uniform()}.db"])
      log = :"l_#{:rand.uniform()}"
      {:ok, _} = EventLog.start_link(db_path: db, name: log)
      on_exit(fn -> File.rm!(db) end)
      %{event_log: log}
    end

    test "unknown task returns INVALID_ARGS", %{event_log: l} do
      assert {:error, :INVALID_ARGS, "unknown task"} = Repo.task_get("", %{"task_id" => "x"}, l)
    end

    test "known task returns event info", %{event_log: l} do
      EventLog.append("t-1", 0, "task.created", %{}, %{}, l)
      {:ok, r, _} = Repo.task_get("", %{"task_id" => "t-1"}, l)
      assert r.task_id == "t-1"
      assert r.events == 1
      assert r.last_type == "task.created"
    end

    test "empty task_id returns INVALID_ARGS", %{event_log: l} do
      assert {:error, :INVALID_ARGS, "task_id is required"} =
               Repo.task_get("", %{"task_id" => ""}, l)
    end
  end
end
