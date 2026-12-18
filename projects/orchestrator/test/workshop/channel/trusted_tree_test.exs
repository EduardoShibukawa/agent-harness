defmodule Workshop.Channel.GitFixture do
  def git(dir, args) do
    {out, 0} = System.cmd("git", args, cd: dir, stderr_to_stdout: true)
    String.trim(out)
  end

  def repo(tmp, tracked_file \\ "tracked.txt") do
    dir = Path.join(tmp, "repo")
    File.mkdir_p!(dir)
    git(dir, ["init", "-q"])
    git(dir, ["config", "user.email", "t@t.com"])
    git(dir, ["config", "user.name", "T"])
    File.write!(Path.join(dir, tracked_file), "defmodule D do\nend\n")
    git(dir, ["add", "."])
    git(dir, ["commit", "-q", "-m", "init"])
    dir
  end
end

defmodule Workshop.Channel.TrustedTreeTest do
  use ExUnit.Case
  alias Workshop.Channel.GitFixture, as: Fixture
  alias Workshop.Channel.TrustedTree, as: Tree

  setup do
    tmp = Path.join(System.tmp_dir!(), "h67_tt_#{:rand.bytes(4) |> Base.encode16(case: :lower)}")
    dir = Fixture.repo(tmp, "denial_test.exs")
    on_exit(fn -> File.rm_rf!(tmp) end)
    {:ok, tmp: tmp, dir: dir}
  end

  defp pin(dir, tmp, verdict \\ "PASS") do
    receipt = Path.join(tmp, "receipt.json")
    sha = Fixture.git(dir, ["rev-parse", "HEAD"])
    body = %{"verdict" => verdict, "git_sha" => sha, "working_tree_hash" => "blake3:x"}
    File.write!(receipt, JSON.encode!(body))
    Tree.pin(dir, receipt_path: receipt, denial_test_path: Path.join(dir, "denial_test.exs"))
  end

  defp denial(dir), do: [denial_test_path: Path.join(dir, "denial_test.exs")]

  # SPEC-H67:AC-2 — a clean PASS tree pins; dirty, FAIL and empty-denial deny.
  test "pin/1 accepts clean and refuses dirty, FAIL and empty", %{tmp: tmp, dir: dir} do
    assert {:ok, pin} = pin(dir, tmp)
    assert :ok = Tree.trusted?(pin, dir, denial(dir))
    File.write!(Path.join(dir, "extra.txt"), "dirty")
    assert {:error, :CHANNEL_UNTRUSTED_TREE} = pin(dir, tmp)
    File.rm!(Path.join(dir, "extra.txt"))
    assert {:error, :CHANNEL_UNTRUSTED_TREE} = pin(dir, tmp, "FAIL")
    File.write!(Path.join(dir, "denial_test.exs"), "")
    Fixture.git(dir, ["add", "."])
    Fixture.git(dir, ["commit", "-q", "-m", "empty"])
    assert {:error, :CHANNEL_UNTRUSTED_TREE} = pin(dir, tmp)
  end

  # SPEC-H67:AC-2 — an edited tracked file or a moved HEAD is untrusted.
  test "trusted?/2 denies edited and diverged worktrees", %{tmp: tmp, dir: dir} do
    worktree = Path.join(tmp, "wt")
    Fixture.git(dir, ["worktree", "add", "-q", worktree])
    assert {:ok, pin} = pin(dir, tmp)
    assert :ok = Tree.trusted?(pin, worktree, denial(worktree))
    File.write!(Path.join(worktree, "denial_test.exs"), "edited\n")
    assert {:error, :CHANNEL_UNTRUSTED_TREE} = Tree.trusted?(pin, worktree, denial(worktree))
    Fixture.git(worktree, ["add", "."])
    Fixture.git(worktree, ["commit", "-q", "-m", "edited"])
    assert {:error, :CHANNEL_UNTRUSTED_TREE} = Tree.trusted?(pin, worktree, denial(worktree))
  end
end
