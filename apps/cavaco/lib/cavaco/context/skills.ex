defmodule Cavaco.Context.Skills do
  @moduledoc "Skills: SKILL.md + scripts/references/assets. Progressive disclosure (name, description, path only)."

  @spec skill_dirs(String.t()) :: [String.t()]
  def skill_dirs(cwd) when is_binary(cwd) do
    base = Path.expand(cwd)
    home = System.user_home!()

    candidates = [
      Path.join(base, ".agent/skills"),
      Path.join(base, ".agents/skills"),
      Path.join(home, ".agents/skills")
    ]

    Enum.filter(candidates, &File.dir?/1)
  end

  @spec list(String.t()) :: [map()]
  def list(cwd) when is_binary(cwd) do
    cwd
    |> skill_dirs()
    |> Enum.flat_map(fn dir ->
      dir
      |> File.ls!()
      |> Enum.filter(fn name -> File.dir?(Path.join(dir, name)) end)
      |> Enum.map(fn name -> parse_skill(Path.join(dir, name)) end)
    end)
  end

  defp parse_skill(dir) do
    skill_file = Path.join(dir, "SKILL.md")

    {name, description} =
      if File.exists?(skill_file) do
        front = skill_file |> File.read!() |> frontmatter()
        {Map.get(front, "name", Path.basename(dir)), Map.get(front, "description", "")}
      else
        {Path.basename(dir), ""}
      end

    %{
      "name" => name,
      "description" => description,
      "path" => skill_file,
      "dir" => dir
    }
  end

  defp frontmatter(body) do
    case String.split(body, "---", parts: 3) do
      ["", front, _] ->
        front
        |> String.split("\n", trim: true)
        |> Enum.reduce(%{}, fn line, acc ->
          case String.split(line, ":", parts: 2) do
            [k, v] -> Map.put(acc, String.trim(k), String.trim(v))
            _ -> acc
          end
        end)

      _ ->
        %{}
    end
  end

  @spec load(String.t()) :: [map()]
  def load(cwd) when is_binary(cwd), do: list(cwd)

  @spec read(map() | String.t()) :: String.t() | nil
  def read(%{"path" => path}) when is_binary(path) do
    if File.exists?(path), do: File.read!(path), else: nil
  end

  def read(path) when is_binary(path) do
    if File.exists?(path), do: File.read!(path), else: nil
  end

  # aliases
  def all(cwd), do: load(cwd)
  def collect(cwd), do: load(cwd)
  def discover(cwd), do: list(cwd)
  def find(cwd), do: list(cwd)
  def walk(cwd), do: list(cwd)
end
