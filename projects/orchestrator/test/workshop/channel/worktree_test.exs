defmodule Workshop.Channel.WorktreeTest do
  use ExUnit.Case
  alias Workshop.Channel.Worktree

  setup do
    tmp = Path.join(System.tmp_dir!(), "h67_wt_#{:rand.bytes(4) |> Base.encode16(case: :lower)}")
    File.mkdir_p!(tmp)
    on_exit(fn -> File.rm_rf!(tmp) end)
    {:ok, tmp: tmp}
  end

  defp git(dir, args) do
    {out, 0} = System.cmd("git", args, cd: dir, stderr_to_stdout: true)
    String.trim(out)
  end

  defp repo(tmp) do
    dir = Path.join(tmp, "repo")
    File.mkdir_p!(dir)
    git(dir, ["init", "-q"])
    git(dir, ["config", "user.email", "t@t.com"])
    git(dir, ["config", "user.name", "T"])
    File.write!(Path.join(dir, "tracked.txt"), "one")
    git(dir, ["add", "."])
    git(dir, ["commit", "-q", "-m", "init"])
    dir
  end

  defp normalize(path), do: String.replace_prefix(path, "/private/var/", "/var/")

  # SPEC-H67:AC-3 — list/1 reports every registered, non-bare worktree.
  test "list/1 sees registered worktrees", %{tmp: tmp} do
    dir = repo(tmp)
    alpha = Path.join(tmp, "wt-alpha")
    beta = Path.join(tmp, "task-beta")
    git(dir, ["worktree", "add", "-q", alpha, "-b", "feature/alpha"])
    git(dir, ["worktree", "add", "-q", beta])
    assert {:ok, worktrees} = Worktree.list(dir)
    paths = Enum.map(worktrees, &normalize(&1.path))
    assert normalize(Path.expand(alpha)) in paths
    assert normalize(Path.expand(beta)) in paths
    assert Enum.all?(worktrees, &(&1.bare == false))
  end

  # SPEC-H67:AC-3 — resolve/2 matches a task_id and denies unknown or ambiguous ids.
  test "resolve/2 matches and denies unknown or ambiguous", %{tmp: tmp} do
    dir = repo(tmp)
    alpha = Path.join(tmp, "wt-alpha")
    git(dir, ["worktree", "add", "-q", alpha, "-b", "feature/alpha"])
    git(dir, ["worktree", "add", "-q", Path.join(tmp, "task-beta")])
    assert {:ok, %{path: alpha_path, branch: "feature/alpha"}} = Worktree.resolve(dir, "alpha")
    assert normalize(alpha_path) == normalize(Path.expand(alpha))
    assert {:ok, %{branch: "task-beta"}} = Worktree.resolve(dir, "task-beta")
    assert {:error, :CHANNEL_WORKTREE_DENIED} = Worktree.resolve(dir, "unknown")
    assert {:error, :CHANNEL_WORKTREE_DENIED} = Worktree.resolve(dir, "../evil")
    git(dir, ["worktree", "add", "-q", Path.join(tmp, "dup"), "-b", "x/dup"])
    git(dir, ["worktree", "add", "-q", Path.join(tmp, "dup2"), "-b", "y/dup"])
    assert {:error, :CHANNEL_WORKTREE_DENIED} = Worktree.resolve(dir, "dup")
  end

  # SPEC-H67:AC-3 — outside, unregistered and Bronze paths are denied.
  test "safe_path?/3 denies outside, unregistered and Bronze paths", %{tmp: tmp} do
    root = Path.join(tmp, "root")
    dir = repo(Path.join(root, "repo"))
    worktree = Path.join(root, "wt-alpha")
    git(dir, ["worktree", "add", "-q", worktree, "-b", "feature/alpha"])
    bronze = Path.join(root, "bronze")
    File.mkdir_p!(bronze)
    File.ln_s!(bronze, Path.join(worktree, "link"))
    opts = [repo: dir, bronze_roots: [bronze]]
    assert Worktree.safe_path?(worktree, root, opts)
    refute Worktree.safe_path?(Path.join(worktree, "link"), root, opts)
    refute Worktree.safe_path?(bronze, root, bronze_roots: [bronze])
    refute Worktree.safe_path?(Path.join(root, "unregistered"), root, opts)
    refute Worktree.safe_path?(Path.join(tmp, "outside"), root, opts)
  end

  # SPEC-H67:AC-3 — fixed-seed property: any path escaping the root is denied.
  test "fixed-seed property: escaping paths are denied", %{tmp: tmp} do
    root = Path.join(tmp, "prop-root")
    File.mkdir_p!(root)
    :rand.seed(:exsplus, {42, 42, 42})

    for _index <- 1..30 do
      escaped = Path.join(root, String.duplicate("../", :rand.uniform(4)) <> "escaped")
      refute Worktree.safe_path?(escaped, root)
    end
  end
end
