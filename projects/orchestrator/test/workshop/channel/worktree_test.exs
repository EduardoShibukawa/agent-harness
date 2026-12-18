defmodule Workshop.Channel.WorktreeTest do
  use ExUnit.Case
  alias Workshop.Channel.GitFixture, as: Fixture
  alias Workshop.Channel.Worktree

  setup do
    tmp = Path.join(System.tmp_dir!(), "h67_wt_#{:rand.bytes(4) |> Base.encode16(case: :lower)}")
    dir = Fixture.repo(tmp)
    on_exit(fn -> File.rm_rf!(tmp) end)
    {:ok, tmp: tmp, dir: dir}
  end

  defp normalize(path), do: String.replace_prefix(path, "/private/var/", "/var/")

  # SPEC-H67:AC-3 — list/1 and resolve/2 match; unknown, ambiguous and invalid ids deny.
  test "list/1 and resolve/2 match or deny ids", %{tmp: tmp, dir: dir} do
    alpha = Path.join(tmp, "wt-alpha")
    Fixture.git(dir, ["worktree", "add", "-q", alpha, "-b", "feature/alpha"])
    Fixture.git(dir, ["worktree", "add", "-q", Path.join(tmp, "task-beta")])
    assert {:ok, worktrees} = Worktree.list(dir)
    assert normalize(alpha) in Enum.map(worktrees, &normalize(&1.path))
    assert Enum.all?(worktrees, &(&1.bare == false))
    assert {:ok, %{path: alpha_path, branch: "feature/alpha"}} = Worktree.resolve(dir, "alpha")
    assert normalize(alpha_path) == normalize(alpha)
    assert {:ok, %{branch: "task-beta"}} = Worktree.resolve(dir, "task-beta")
    assert {:error, :CHANNEL_WORKTREE_DENIED} = Worktree.resolve(dir, "unknown")
    assert {:error, :CHANNEL_WORKTREE_DENIED} = Worktree.resolve(dir, "../evil")
    Fixture.git(dir, ["worktree", "add", "-q", Path.join(tmp, "dup"), "-b", "x/dup"])
    Fixture.git(dir, ["worktree", "add", "-q", Path.join(tmp, "dup2"), "-b", "y/dup"])
    assert {:error, :CHANNEL_WORKTREE_DENIED} = Worktree.resolve(dir, "dup")
  end

  # SPEC-H67:AC-3 — outside, unregistered and Bronze paths are denied; fixed-seed property.
  test "safe_path?/3 denies escaped paths", %{tmp: tmp, dir: dir} do
    root = Path.join(tmp, "root")
    worktree = Path.join(root, "wt-alpha")
    Fixture.git(dir, ["worktree", "add", "-q", worktree, "-b", "feature/alpha"])
    bronze = Path.join(root, "bronze")
    File.mkdir_p!(bronze)
    File.ln_s!(bronze, Path.join(worktree, "link"))
    opts = [repo: dir, bronze_roots: [bronze]]
    assert Worktree.safe_path?(worktree, root, opts)
    refute Worktree.safe_path?(Path.join(worktree, "link"), root, opts)
    refute Worktree.safe_path?(Path.join(root, "unregistered"), root, opts)
    refute Worktree.safe_path?(Path.join(tmp, "outside"), root, opts)
    :rand.seed(:exsplus, {42, 42, 42})

    for _index <- 1..30 do
      escaped = Path.join(root, String.duplicate("../", :rand.uniform(4)) <> "escaped")
      refute Worktree.safe_path?(escaped, root, opts)
    end
  end
end
