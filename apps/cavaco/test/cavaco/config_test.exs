defmodule Cavaco.ConfigTest do
  use ExUnit.Case, async: true

  alias Cavaco.{Config, Trust}

  # SPEC-H73:AC-1 — roots are ordered farthest to closest.
  test "roots/2 orders global, workdir parents, then project" do
    roots = Config.roots("/repo/app", "/home/dev")

    assert roots == [
             {:global, "/home/dev/.cavaco"},
             {:workdir_parent, "/.agent"},
             {:workdir_parent, "/repo/.agent"},
             {:project, "/repo/app/.agent"}
           ]
  end

  test "roots/2 includes every ancestor of the cwd" do
    roots = Config.roots("/a/b/c", "/home/dev")

    assert {:workdir_parent, "/.agent"} in roots
    assert {:workdir_parent, "/a/.agent"} in roots
    assert {:workdir_parent, "/a/b/.agent"} in roots
    # The cwd itself is the project root, not a parent root.
    refute Enum.any?(roots, fn {scope, path} ->
             scope == :workdir_parent and path == "/a/b/c/.agent"
           end)
  end

  # SPEC-H73:AC-1 — closest root wins on merge.
  test "resolve/3 merges scopes with the closest root winning" do
    roots = [
      {:global, "/home/dev/.cavaco"},
      {:workdir_parent, "/repo/.agent"},
      {:project, "/repo/app/.agent"}
    ]

    loader = fn
      "/home/dev/.cavaco" -> %{"model" => "global-model", "retries" => 3}
      "/repo/.agent" -> %{"retries" => 2, "nested" => %{"a" => 1, "b" => 2}}
      "/repo/app/.agent" -> %{"model" => "project-model", "nested" => %{"b" => 3}}
      _ -> nil
    end

    assert Config.resolve(roots, loader) == %{
             "model" => "project-model",
             "retries" => 2,
             "nested" => %{"a" => 1, "b" => 3}
           }
  end

  test "resolve/3 skips roots whose loader returns nil" do
    roots = [{:global, "/home/dev/.cavaco"}, {:project, "/repo/app/.agent"}]

    loader = fn
      "/repo/app/.agent" -> %{"only" => "project"}
      _ -> nil
    end

    assert Config.resolve(roots, loader) == %{"only" => "project"}
  end

  # SPEC-H73:AC-1 — untrusted folders cannot load project config.
  test "resolve/3 skips the project root when trust_project is false" do
    roots = [{:global, "/home/dev/.cavaco"}, {:project, "/repo/app/.agent"}]

    loader = fn
      "/home/dev/.cavaco" -> %{"model" => "global-model"}
      "/repo/app/.agent" -> %{"model" => "project-model", "secret" => "leak"}
    end

    assert Config.resolve(roots, loader, trust_project: false) == %{"model" => "global-model"}

    # Same roots, trusted: project config loads and wins.
    assert Config.resolve(roots, loader, trust_project: true) ==
             %{"model" => "project-model", "secret" => "leak"}
  end

  test "load/4 builds roots from cwd and home and resolves them" do
    loader = fn
      "/home/dev/.cavaco" -> %{"a" => 1}
      "/repo/app/.agent" -> %{"a" => 2}
      _ -> nil
    end

    assert Config.load("/repo/app", "/home/dev", loader) == %{"a" => 2}
  end

  # SPEC-H73:AC-1 — trust list is JSON under the user root; untrusted skip.
  test "trust file round-trips as JSON and gates project config" do
    dir = Path.join(System.tmp_dir!(), "agent-config-test-#{System.unique_integer([:positive])}")

    try do
      trust_path = Trust.file_path(dir)
      assert trust_path == Path.join(dir, "trust.json")

      # Missing file: empty trust list.
      assert {:ok, []} = Trust.load(trust_path)

      :ok = Trust.store(trust_path, ["/repo/app"])
      assert {:ok, ["/repo/app"]} = Trust.load(trust_path)
      assert File.read!(trust_path) =~ ~s("trusted")

      roots = [{:global, Path.join(dir, ".cavaco")}, {:project, "/repo/app/.agent"}]

      loader = fn _ -> %{"model" => "project-model"} end

      # Folder is trusted: project config loads.
      {:ok, trusted} = Trust.load(trust_path)
      assert Trust.trusted?("/repo/app", trusted)

      assert Config.resolve(roots, loader, trust_project: Trust.trusted?("/repo/app", trusted)) ==
               %{"model" => "project-model"}

      # Folder is not trusted: project config is skipped.
      refute Trust.trusted?("/other/repo", trusted)

      project_only_loader = fn path ->
        if path == "/repo/app/.agent", do: %{"model" => "project-model"}, else: nil
      end

      assert Config.resolve(roots, project_only_loader,
               trust_project: Trust.trusted?("/other/repo", trusted)
             ) ==
               %{}
    after
      File.rm_rf(dir)
    end
  end

  test "Trust trusted?/2 accepts trusted ancestors" do
    assert Trust.trusted?("/repo/app/src", ["/repo/app"])
    assert Trust.trusted?("/repo/app", ["/repo/app"])
    refute Trust.trusted?("/repo/other", ["/repo/app"])
  end
end
