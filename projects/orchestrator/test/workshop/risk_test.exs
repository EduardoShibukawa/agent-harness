defmodule Workshop.RiskTest do
  use ExUnit.Case
  alias Workshop.Risk

  test "classify/1 returns :high for empty list" do
    assert Risk.classify([]) == :high
  end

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
end
