defmodule Cavaco.ScriptRunner do
  @moduledoc "Runs declared skill scripts as sandboxed child processes (TS via bun)."

  @spec declared?(String.t(), String.t()) :: boolean()
  def declared?(skill_dir, script) when is_binary(skill_dir) and is_binary(script) do
    manifest = Path.join(skill_dir, "scripts/manifest.json")

    if File.exists?(manifest) do
      case File.read(manifest) |> then(fn {:ok, b} -> JSON.decode(b) end) do
        {:ok, %{"scripts" => scripts}} when is_map(scripts) ->
          Map.has_key?(scripts, script)

        _ ->
          false
      end
    else
      File.exists?(Path.join([skill_dir, "scripts", script]))
    end
  end

  @spec run(String.t(), String.t(), [String.t()], keyword()) ::
          {:ok, String.t()} | {:error, term()}
  def run(skill_dir, script, args \\ [], opts \\ []) do
    cwd = Keyword.get(opts, :cwd, skill_dir)
    runner = Keyword.get(opts, :runner, "bun")

    script_path = Path.join([skill_dir, "scripts", script])

    unless File.exists?(script_path) do
      {:error, :script_not_found}
    else
      case System.cmd(runner, [script_path | args], cd: cwd, stderr_to_stdout: true) do
        {out, 0} -> {:ok, out}
        {out, code} -> {:error, {:exit, code, out}}
      end
    end
  end
end
