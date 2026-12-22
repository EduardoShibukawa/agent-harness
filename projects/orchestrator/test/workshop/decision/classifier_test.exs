defmodule Workshop.Decision.ClassifierTest do
  use ExUnit.Case, async: true

  test "yes please -> approve" do
    assert Workshop.Decision.Classifier.classify(%{"text" => "yes please"}) ==
             {:decide, :approve, "keyword:approve"}
  end

  test "I know the token -> fall_through" do
    assert Workshop.Decision.Classifier.classify(%{"text" => "I know the token"}) == :fall_through
  end

  test "no -> deny" do
    assert Workshop.Decision.Classifier.classify(%{"text" => "no"}) ==
             {:decide, :deny, "keyword:deny"}
  end

  test "reject it -> deny" do
    assert Workshop.Decision.Classifier.classify(%{"text" => "reject it"}) ==
             {:decide, :deny, "keyword:deny"}
  end

  test "yes but no -> fall_through" do
    assert Workshop.Decision.Classifier.classify(%{"text" => "yes but no"}) == :fall_through
  end

  test "empty string -> fall_through" do
    assert Workshop.Decision.Classifier.classify(%{"text" => ""}) == :fall_through
  end

  test "string key map %{\"text\" => \"OK\"} -> approve" do
    assert Workshop.Decision.Classifier.classify(%{"text" => "OK"}) ==
             {:decide, :approve, "keyword:approve"}
  end
end
