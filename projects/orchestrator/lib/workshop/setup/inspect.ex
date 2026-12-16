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
          mise_tasks: [String.t()],
          bun_scripts: [String.t()],
          harness_yaml_present: boolean(),
          secret_names: [String.t()],
          protected_paths: [String.t()]
        }

  @spec run(String.t()) :: {:ok, inspection()} | {:error, String.t()}
  def run(wt) do
    with {:ok, remote} <- gh_remote(wt),
         {:ok, branch} <- gh_branch(wt, remote),
         {:ok, vis} <- gh_vis(wt, remote),
         {:ok, caps} <- gh_caps(wt, remote, branch) do
      {:ok,
       %{
         remote: remote,
         default_branch: branch,
         visibility: vis,
         plan_capabilities: caps,
         existing_workflows: ls_workflows(wt),
         mise_tasks: ls_mise(wt),
         bun_scripts: ls_bun(wt),
         harness_yaml_present: has_harness?(wt),
         secret_names: yaml_list(wt, "secrets"),
         protected_paths: yaml_list(wt, "protected_paths")
       }}
    else
      {:error, r} -> {:error, r}
    end
  end

  defp gh_remote(wt), do: sh(wt, ~w(git remote get-url origin))

  defp gh_branch(wt, r) do
    sh(wt, ~w(git ls-remote --symref) ++ [r, "HEAD"])
    |> then(fn {:ok, o} ->
      {:ok,
       o |> String.split("\t") |> Enum.at(1) |> String.replace("refs/heads/", "") |> String.trim()}
    end)
  end

  defp gh_vis(wt, r) do
    sh(wt, ~w(gh api repos/#{repo(r)} --jq .visibility))
    |> then(fn {:ok, o} -> {:ok, if(String.trim(o) == "public", do: :public, else: :private)} end)
  end

  defp gh_caps(wt, r, b) do
    repo = repo(r)

    {:ok,
     %{
       branch_protection: check(wt, "repos/#{repo}/branches/#{b}/protection"),
       rulesets: check(wt, "repos/#{repo}/rulesets"),
       merge_queue: check(wt, "repos/#{repo}/merge_queue")
     }}
  end

  defp check(wt, ep) do
    case System.cmd("gh", ["api", ep], cd: wt, stderr_to_stdout: true) do
      {_, 0} -> :available
      {_, 403} -> :unavailable_on_plan
      _ -> :unavailable_on_plan
    end
  end

  defp repo(r),
    do:
      r
      |> String.replace("git@github.com:", "")
      |> String.replace("https://github.com/", "")
      |> String.replace(".git", "")

  defp sh(wt, args) do
    case System.cmd(hd(args), tl(args), cd: wt, stderr_to_stdout: true) do
      {o, 0} -> {:ok, String.trim(o)}
      {o, _} -> {:error, String.trim(o)}
    end
  end

  defp ls_workflows(wt) do
    case File.ls(Path.join([wt, ".github", "workflows"])) do
      {:ok, f} ->
        Enum.filter(f, &(&1 =~ ~r/\.ya?ml$/))
        |> Enum.map(&Path.join([".github", "workflows", &1]))
        |> Enum.sort()

      _ ->
        []
    end
  end

  defp ls_mise(wt) do
    case System.cmd("mise", ["tasks", "--json"], cd: wt, stderr_to_stdout: true) do
      {o, 0} ->
        JSON.decode(o)
        |> then(fn
          {:ok, m} -> Map.keys(m) |> Enum.sort()
          _ -> ls_mise_fb(wt)
        end)

      _ ->
        ls_mise_fb(wt)
    end
  end

  defp ls_mise_fb(wt) do
    case File.read(Path.join([wt, "mise.toml"])) do
      {:ok, c} ->
        String.split(c, "\n")
        |> Enum.filter(&String.starts_with?(String.trim(&1), "[tasks."))
        |> Enum.map(
          &(&1
            |> String.trim()
            |> String.replace("[tasks.", "")
            |> String.replace("]", "")
            |> String.trim())
        )
        |> Enum.sort()

      _ ->
        []
    end
  end

  defp ls_bun(wt) do
    case File.read(Path.join([wt, "package.json"])) do
      {:ok, c} ->
        JSON.decode(c)
        |> then(fn
          {:ok, %{"scripts" => s}} -> Map.keys(s) |> Enum.sort()
          _ -> []
        end)

      _ ->
        []
    end
  end

  defp has_harness?(wt), do: File.exists?(Path.join([wt, "harness.yaml"]))

  defp yaml_list(wt, k) do
    case File.read(Path.join([wt, "harness.yaml"])) do
      {:ok, c} -> parse_yaml(c, k)
      _ -> []
    end
  end

  defp parse_yaml(c, k) do
    Enum.reduce(String.split(c, "\n"), {false, []}, fn l, {s, a} ->
      t = String.trim(l)

      cond do
        String.starts_with?(t, "#{k}:") -> {true, a}
        s and String.starts_with?(t, "-") -> {true, [String.trim(t, "- \"' ") | a]}
        s and t == "" -> {true, a}
        s and not String.starts_with?(t, " ") and not String.starts_with?(t, "-") -> {false, a}
        true -> {s, a}
      end
    end)
    |> elem(1)
    |> Enum.reverse()
    |> Enum.uniq()
    |> Enum.sort()
  end
end
