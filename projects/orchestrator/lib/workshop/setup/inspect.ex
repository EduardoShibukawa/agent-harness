defmodule Workshop.Setup.Inspect do
  @moduledoc "Repository inspection for workshop setup."
  @type inspection :: %{
          remote: String.t(),
          default_branch: String.t(),
          visibility: :public | :private,
          plan_capabilities: %{
            branch_protection: :available | :unavailable_on_plan,
            rulesets: :available | :unavailable_on_plan,
            merge_queue: :available | :unavailable_on_plan
          },
          existing_workflows: [String.t()],
          mise_tasks: [String.t()] | :unavailable,
          bun_scripts: [String.t()],
          harness_yaml_present: boolean(),
          secret_names: [String.t()] | :unavailable
        }

  @spec run(String.t()) :: {:ok, inspection()} | {:error, String.t()}
  def run(worktree) do
    with {:ok, remote} <- gh_remote(worktree),
         {:ok, branch} <- gh_branch(worktree, remote),
         {:ok, visibility} <- gh_vis(worktree, remote),
         {:ok, caps} <- gh_caps(worktree, remote, branch) do
      {:ok,
       %{
         remote: remote,
         default_branch: branch,
         visibility: visibility,
         plan_capabilities: caps,
         existing_workflows: ls_workflows(worktree),
         mise_tasks: ls_mise(worktree),
         bun_scripts: ls_bun(worktree),
         harness_yaml_present: has_harness?(worktree),
         secret_names: ls_secrets(worktree, remote)
       }}
    else
      {:error, r} -> {:error, r}
    end
  end

  defp gh_remote(worktree), do: sh(worktree, ~w(git remote get-url origin))

  defp gh_branch(worktree, remote) do
    sh(worktree, ~w(git ls-remote --symref) ++ [remote, "HEAD"])
    |> then(fn {:ok, output} ->
      {:ok,
       output
       |> String.split("\t")
       |> Enum.at(1)
       |> String.replace("refs/heads/", "")
       |> String.trim()}
    end)
  end

  defp gh_vis(worktree, remote) do
    sh(worktree, ~w(gh api repos/#{repo(remote)} --jq .visibility))
    |> then(fn {:ok, output} ->
      {:ok, if(String.trim(output) == "public", do: :public, else: :private)}
    end)
  end

  defp gh_caps(worktree, remote, branch) do
    repo = repo(remote)

    {:ok,
     %{
       branch_protection: check(worktree, "repos/#{repo}/branches/#{branch}/protection"),
       rulesets: check(worktree, "repos/#{repo}/rulesets"),
       merge_queue: check(worktree, "repos/#{repo}/merge_queue")
     }}
  end

  defp check(worktree, endpoint) do
    case System.cmd("gh", ["api", endpoint], cd: worktree, stderr_to_stdout: true) do
      {_, 0} -> :available
      {_, 403} -> :unavailable_on_plan
      _ -> :unavailable_on_plan
    end
  end

  defp repo(remote) do
    remote
    |> String.replace("git@github.com:", "")
    |> String.replace("https://github.com/", "")
    |> String.replace(".git", "")
  end

  defp sh(worktree, args) do
    case System.cmd(hd(args), tl(args), cd: worktree, stderr_to_stdout: true) do
      {output, 0} -> {:ok, String.trim(output)}
      {output, _} -> {:error, String.trim(output)}
    end
  end

  defp ls_workflows(worktree) do
    case File.ls(Path.join([worktree, ".github", "workflows"])) do
      {:ok, files} ->
        Enum.filter(files, &(&1 =~ ~r/\.ya?ml$/))
        |> Enum.map(&Path.join([".github", "workflows", &1]))
        |> Enum.sort()

      _ ->
        []
    end
  end

  defp ls_mise(worktree) do
    case System.cmd("mise", ["tasks", "--json"], cd: worktree, stderr_to_stdout: true) do
      {output, 0} ->
        case JSON.decode(output) do
          {:ok, list} when is_list(list) ->
            Enum.map(list, & &1["name"]) |> Enum.sort()

          _ ->
            :unavailable
        end

      _ ->
        :unavailable
    end
  end

  defp ls_bun(worktree) do
    case File.read(Path.join([worktree, "package.json"])) do
      {:ok, content} ->
        case JSON.decode(content) do
          {:ok, %{"scripts" => scripts}} when is_map(scripts) -> Map.keys(scripts) |> Enum.sort()
          _ -> []
        end

      _ ->
        []
    end
  end

  defp has_harness?(worktree), do: File.exists?(Path.join([worktree, "harness.yaml"]))

  defp ls_secrets(worktree, remote) do
    repo = repo(remote)

    case System.cmd("gh", ["api", "repos/#{repo}/actions/secrets", "--jq", ".secrets[].name"],
           cd: worktree,
           stderr_to_stdout: true
         ) do
      {output, 0} ->
        output
        |> String.split("\n", trim: true)
        |> Enum.sort()

      {_, 403} ->
        :unavailable

      {_, 404} ->
        :unavailable

      _ ->
        :unavailable
    end
  end
end
