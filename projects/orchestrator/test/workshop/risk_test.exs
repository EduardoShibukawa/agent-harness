defmodule Workshop.RiskTest do
  use ExUnit.Case
  alias Workshop.Risk

  # SPEC-H64:AC-2 — deterministic floor; unknown defaults to high.
  test "classify/1 returns :high for empty list" do
    assert Risk.classify([]) == :high
  end

  # SPEC-H64:AC-2 — protected paths are critical.
  test "classify/1 returns :critical for secret path" do
    assert Risk.classify(["secrets"]) == :critical
  end

  test "classify/1 returns :high for lib/workshop path" do
    assert Risk.classify(["lib/workshop"]) == :high
  end

  test "classify/1 returns :high for mix.exs file" do
    assert Risk.classify(["mix.exs"]) == :high
  end

  test "classify/1 returns :low for docs paths" do
    assert Risk.classify(["docs/anything"]) == :low
  end

  test "classify/1 returns :medium for other paths" do
    assert Risk.classify(["other/path"]) == :medium
  end

  # SPEC-H79 — docs/apps/<app>/specs/ is critical, docs/apps/<app>/tasks/ is low (handled by classify logic)
  test "classify/1 returns :critical for docs/apps/*/specs/ paths" do
    assert Risk.classify(["docs/apps/hkit/specs/SPEC-H79.md"]) == :critical
    assert Risk.classify(["docs/apps/foo/specs/any.md"]) == :critical
  end

  test "classify/1 returns :low for docs-only paths including docs/apps/*/tasks/" do
    assert Risk.classify(["docs/apps/hkit/tasks/T01.md"]) == :low
    assert Risk.classify(["docs/apps/foo/tasks/T02.md"]) == :low
    assert Risk.classify(["docs/reports/x.md"]) == :low
    assert Risk.classify(["docs/best-practices/y.md"]) == :low
    assert Risk.classify(["docs/tasks/z.md"]) == :low
  end
end
