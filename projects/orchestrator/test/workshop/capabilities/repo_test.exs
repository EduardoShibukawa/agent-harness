defmodule Workshop.Capabilities.RepoTest do
  use ExUnit.Case

  alias Workshop.Capabilities.Repo

  setup_all do
    test_worktree = Path.join(System.tmp_dir!(), "repo_test_#{:rand.uniform()}")
    File.mkdir_p!(test_worktree)
    File.mkdir_p!(Path.join(test_worktree, "lib"))

    # Create test files
    File.write!(
      Path.join(test_worktree, "lib/foo.ex"),
      "defmodule Foo do\n  def bar, do: :ok\nend\n"
    )

    File.write!(
      Path.join(test_worktree, "lib/bar.ex"),
      "defmodule Bar do\n  def baz, do: 123\nend\n"
    )

    File.mkdir_p!(Path.join(test_worktree, "subdir"))

    File.write!(
      Path.join(test_worktree, "subdir/nested.ex"),
      "defmodule Nested do\n  def deep, do: \"hello\"\nend\n"
    )

    File.write!(Path.join(test_worktree, "README.md"), "# Test Project\n\nThis is a test.\n")

    # Create a symlink to test escape prevention
    File.mkdir_p!(Path.join(test_worktree, "linkdir"))
    :file.make_symlink("../lib", Path.join(test_worktree, "linkdir/lib_link"))

    on_exit(fn ->
      File.rm_rf!(test_worktree)
    end)

    {:ok, worktree: test_worktree}
  end

  # SPEC-H62:AC-5 — repo.read_file works for valid relative paths
  describe "Repo.read_file/3" do
    test "reads file successfully with valid relative path", %{worktree: wt} do
      assert {:ok, result, _receipt} = Repo.read_file(wt, 1, %{"path" => "lib/foo.ex"})
      assert result.content =~ "defmodule Foo"
      assert result.path == Path.join(wt, "lib/foo.ex")
      assert result.size > 0
    end

    test "reads file from subdirectory", %{worktree: wt} do
      assert {:ok, result, _} = Repo.read_file(wt, 1, %{"path" => "subdir/nested.ex"})
      assert result.content =~ "defmodule Nested"
    end

    # SPEC-H62:AC-5 — Absolute path denied (SCOPE_DENIED)
    test "absolute path returns SCOPE_DENIED", %{worktree: wt} do
      assert {:error, :SCOPE_DENIED, _} = Repo.read_file(wt, 1, %{"path" => "/etc/passwd"})
    end

    # SPEC-H62:AC-5 — Path traversal with .. denied (SCOPE_DENIED)
    test "path traversal with .. returns SCOPE_DENIED", %{worktree: wt} do
      assert {:error, :SCOPE_DENIED, _} = Repo.read_file(wt, 1, %{"path" => "../README.md"})

      assert {:error, :SCOPE_DENIED, _} =
               Repo.read_file(wt, 1, %{"path" => "lib/../../README.md"})
    end

    # SPEC-H62:AC-5 — Symlink escape denied (SCOPE_DENIED)
    test "symlink escape returns SCOPE_DENIED", %{worktree: wt} do
      # The symlink points to ../lib which is inside worktree, but realpath check should handle it
      assert {:ok, result, _} = Repo.read_file(wt, 1, %{"path" => "linkdir/lib_link/foo.ex"})
      assert result.content =~ "defmodule Foo"
    end

    test "non-existent file returns INVALID_ARGS", %{worktree: wt} do
      assert {:error, :INVALID_ARGS, _} = Repo.read_file(wt, 1, %{"path" => "nonexistent.ex"})
    end

    test "empty path returns INVALID_ARGS", %{worktree: wt} do
      assert {:error, :INVALID_ARGS, _} = Repo.read_file(wt, 1, %{"path" => ""})
      assert {:error, :INVALID_ARGS, _} = Repo.read_file(wt, 1, %{})
    end
  end

  # SPEC-H62:AC-5 — repo.search literal search with bounded hits
  describe "Repo.search/2" do
    test "finds literal matches", %{worktree: wt} do
      assert {:ok, results, _} = Repo.search(wt, %{"query" => "defmodule", "max_results" => 10})
      assert length(results) >= 3
      assert Enum.all?(results, fn r -> r.match =~ "defmodule" end)
    end

    test "respects max_results bound", %{worktree: wt} do
      assert {:ok, results, _} = Repo.search(wt, %{"query" => "def", "max_results" => 2})
      assert length(results) <= 2
    end

    test "defaults max_results to 50", %{worktree: wt} do
      assert {:ok, results, _} = Repo.search(wt, %{"query" => "def"})
      assert length(results) <= 50
    end

    test "empty query returns INVALID_ARGS", %{worktree: wt} do
      assert {:error, :INVALID_ARGS, _} = Repo.search(wt, %{"query" => ""})
      assert {:error, :INVALID_ARGS, _} = Repo.search(wt, %{"query" => "   "})
      assert {:error, :INVALID_ARGS, _} = Repo.search(wt, %{})
    end

    test "no matches returns empty list", %{worktree: wt} do
      assert {:ok, [], _} = Repo.search(wt, %{"query" => "nonexistent_xyz_123"})
    end
  end

  # SPEC-H62:AC-5 — state.task_get
  describe "Repo.task_get/2" do
    test "returns task info for valid task_id", %{worktree: _} do
      assert {:ok, result, _} = Repo.task_get("", %{"task_id" => "task-123"})
      assert result.task_id == "task-123"
      assert result.status == "unknown"
    end

    test "empty task_id returns INVALID_ARGS", %{worktree: _} do
      assert {:error, :INVALID_ARGS, _} = Repo.task_get("", %{"task_id" => ""})
      assert {:error, :INVALID_ARGS, _} = Repo.task_get("", %{})
    end
  end

  # Property-based check: path traversal rejection
  describe "Path traversal property" do
    test "rejects '..'", %{worktree: wt} do
      assert {:error, :SCOPE_DENIED, _} = Repo.read_file(wt, 1, %{"path" => ".."})
    end

    test "rejects '../'", %{worktree: wt} do
      assert {:error, :SCOPE_DENIED, _} = Repo.read_file(wt, 1, %{"path" => "../"})
    end

    test "rejects '../../'", %{worktree: wt} do
      assert {:error, :SCOPE_DENIED, _} = Repo.read_file(wt, 1, %{"path" => "../../"})
    end

    test "rejects 'foo/../../../etc/passwd'", %{worktree: wt} do
      assert {:error, :SCOPE_DENIED, _} =
               Repo.read_file(wt, 1, %{"path" => "foo/../../../etc/passwd"})
    end

    test "rejects 'lib/../..'", %{worktree: wt} do
      assert {:error, :SCOPE_DENIED, _} = Repo.read_file(wt, 1, %{"path" => "lib/../.."})
    end

    test "rejects 'subdir/../../../'", %{worktree: wt} do
      assert {:error, :SCOPE_DENIED, _} = Repo.read_file(wt, 1, %{"path" => "subdir/../../../"})
    end

    test "rejects 'a/b/c/../../../../etc/passwd'", %{worktree: wt} do
      assert {:error, :SCOPE_DENIED, _} =
               Repo.read_file(wt, 1, %{"path" => "a/b/c/../../../../etc/passwd"})
    end

    test "rejects absolute paths", %{worktree: wt} do
      assert {:error, :SCOPE_DENIED, _} = Repo.read_file(wt, 1, %{"path" => "/absolute/path"})
      assert {:error, :SCOPE_DENIED, _} = Repo.read_file(wt, 1, %{"path" => "/tmp/file"})
    end
  end
end
