defmodule Workshop.Channel.TrustedTreeTest do
  use ExUnit.Case
  alias Workshop.Channel.TrustedTree

  setup do
    tmp = Path.join(System.tmp_dir!(), "h67_tt_#{:rand.bytes(4) |> Base.encode16(case: :lower)}")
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
    File.write!(Path.join(dir, "denial_test.exs"), "defmodule D do\nend\n")
    git(dir, ["add", "."])
    git(dir, ["commit", "-q", "-m", "init"])
    dir
  end

  defp receipt(tmp, sha, verdict \\ "PASS") do
    path = Path.join(tmp, "receipt.json")

    File.write!(
      path,
      JSON.encode!(%{
        "verdict" => verdict,
        "git_sha" => sha,
        "working_tree_hash" => "blake3:abc123"
      })
    )

    path
  end

  defp pin(dir, receipt_path) do
    TrustedTree.pin(dir,
      receipt_path: receipt_path,
      denial_test_path: Path.join(dir, "denial_test.exs")
    )
  end

  defp denial(dir), do: [denial_test_path: Path.join(dir, "denial_test.exs")]

  # SPEC-H67:AC-2 — a clean tree with a matching PASS receipt pins and re-checks.
  test "pin/1 accepts a clean tree and trusted?/2 re-checks it", %{tmp: tmp} do
    dir = repo(tmp)
    sha = git(dir, ["rev-parse", "HEAD"])
    assert {:ok, pinned} = pin(dir, receipt(tmp, sha))
    assert pinned.git_sha == sha
    assert String.length(pinned.tests_frozen_sha) == 12
    assert :ok = TrustedTree.trusted?(pinned, dir, denial(dir))
  end

  # SPEC-H67:AC-2 — dirty tree, FAIL receipt and empty denial test are refused.
  test "pin/1 refuses dirty, FAIL and empty-denial trees", %{tmp: tmp} do
    dir = repo(tmp)
    sha = git(dir, ["rev-parse", "HEAD"])
    File.write!(Path.join(dir, "extra.txt"), "dirty")
    assert {:error, :CHANNEL_UNTRUSTED_TREE} = pin(dir, receipt(tmp, sha))
    File.rm!(Path.join(dir, "extra.txt"))
    assert {:error, :CHANNEL_UNTRUSTED_TREE} = pin(dir, receipt(tmp, sha, "FAIL"))
    File.write!(Path.join(dir, "denial_test.exs"), "")
    git(dir, ["add", "."])
    git(dir, ["commit", "-q", "-m", "empty"])

    assert {:error, :CHANNEL_UNTRUSTED_TREE} =
             pin(dir, receipt(tmp, git(dir, ["rev-parse", "HEAD"])))
  end

  # SPEC-H67:AC-2 — an edited tracked file or a moved HEAD is untrusted.
  test "trusted?/2 denies edited and diverged worktrees", %{tmp: tmp} do
    dir = repo(tmp)
    worktree = Path.join(tmp, "wt")
    git(dir, ["worktree", "add", "-q", worktree])
    assert {:ok, pinned} = pin(dir, receipt(tmp, git(dir, ["rev-parse", "HEAD"])))
    assert :ok = TrustedTree.trusted?(pinned, worktree, denial(worktree))
    File.write!(Path.join(worktree, "denial_test.exs"), "edited\n")

    assert {:error, :CHANNEL_UNTRUSTED_TREE} =
             TrustedTree.trusted?(pinned, worktree, denial(worktree))

    git(worktree, ["add", "."])
    git(worktree, ["commit", "-q", "-m", "edited"])

    assert {:error, :CHANNEL_UNTRUSTED_TREE} =
             TrustedTree.trusted?(pinned, worktree, denial(worktree))
  end
end
