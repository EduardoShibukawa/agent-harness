defmodule Workshop.Ci.WorkflowTest do
  use ExUnit.Case, async: true

  @repo Path.expand("../../../../..", __DIR__)
  @ci Path.join(@repo, ".github/workflows/ci.yml")
  @mise Path.join(@repo, "mise.toml")

  # SPEC-H64:AC-1 — required checks run on pull_request and merge_group from mise tasks.
  test "CI workflow runs required checks on pull_request and merge_group" do
    ci = File.read!(@ci)
    assert ci =~ "pull_request:"
    assert ci =~ "merge_group:"

    for task <- [
          "mise run lint",
          "mise run test-all",
          "mise run hkit:verify",
          "mise run workshop:check"
        ] do
      assert ci =~ task
    end

    for line <- String.split(ci, "\n"), String.contains?(line, "uses:") do
      assert line =~ ~r/uses: [^\s]+@[0-9a-f]{40}/
    end
  end

  # SPEC-H64:AC-7 — mise and bun are pinned; bun covers adapters and catalogs.
  test "stack includes mise and bun" do
    mise = File.read!(@mise)
    assert mise =~ ~r/^bun = /m
    assert mise =~ "bun test"
  end
end
