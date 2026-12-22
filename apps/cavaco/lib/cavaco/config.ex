defmodule Cavaco.Config do
  @moduledoc """
  Config scope resolution for the agent app.

  Scope roots, ordered farthest to closest:

    * `:global` — the user root, `~/.cavaco`
    * `:workdir_parent` — `.agent/` directories found walking up from the
      cwd's parents (never the cwd itself)
    * `:project` — `.agent/` inside the cwd

  The closest root wins: keys from nearer scopes override keys from farther
  ones, with maps merged deeply and every other value replaced.

  Resolution is pure. Callers inject a loader function
  (`path -> map() | nil`) so tests never touch the real home directory; a
  loader returning `nil` marks the root as absent and it is skipped.
  """

  @type scope :: :global | :workdir_parent | :project
  @type root :: {scope(), String.t()}
  @type loader :: (String.t() -> map() | nil)

  @doc """
  Returns the scope roots for `cwd` under `home`, ordered farthest to
  closest: global, then workdir parents, then the project root.
  """
  @spec roots(String.t(), String.t()) :: [root()]
  def roots(cwd, home) do
    global = {:global, Path.join(home, ".cavaco")}
    parents = cwd |> Path.dirname() |> parent_roots()
    project = {:project, Path.join(cwd, ".agent")}

    [global | parents ++ [project]]
  end

  @doc """
  Resolves config from `roots` using `loader`, merging farthest to closest
  so the closest root wins.

  Options:

    * `:trust_project` — when `false`, the `:project` root is skipped
      (untrusted folders cannot load project config). Default `true`.
  """
  @spec resolve([root()], loader(), keyword()) :: map()
  def resolve(roots, loader, opts \\ []) do
    trust_project? = Keyword.get(opts, :trust_project, true)

    roots
    |> Enum.filter(fn
      {:project, _} -> trust_project?
      {_scope, _path} -> true
    end)
    |> Enum.map(fn {scope, path} -> {scope, path, loader.(path)} end)
    |> Enum.reject(fn {_scope, _path, data} -> is_nil(data) end)
    |> Enum.reduce(%{}, fn {_scope, _path, data}, acc -> deep_merge(acc, data) end)
  end

  @doc """
  Convenience wrapper: builds `roots(cwd, home)` and resolves them.
  """
  @spec load(String.t(), String.t(), loader(), keyword()) :: map()
  def load(cwd, home, loader, opts \\ []) do
    cwd |> roots(home) |> resolve(loader, opts)
  end

  defp parent_roots(dir) do
    dir |> up_dirs([]) |> Enum.map(&{:workdir_parent, Path.join(&1, ".agent")})
  end

  # Walks up from `dir`, returning ancestors farthest-first (including /
  # when reachable).
  defp up_dirs(dir, acc) do
    parent = Path.dirname(dir)

    cond do
      dir == "" -> acc
      parent == dir -> [dir | acc]
      true -> up_dirs(parent, [dir | acc])
    end
  end

  defp deep_merge(left, right) when is_map(left) and is_map(right) do
    Map.merge(left, right, fn _key, l, r -> deep_merge(l, r) end)
  end

  defp deep_merge(_left, right), do: right
end
