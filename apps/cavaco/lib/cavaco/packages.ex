defmodule Cavaco.Packages do
  @moduledoc "Package manifest validation and local install."

  @required ~w(name version)

  @spec validate(map()) :: {:ok, map()} | {:error, term()}
  def validate(manifest) when is_map(manifest) do
    missing = Enum.filter(@required, fn k -> not Map.has_key?(manifest, k) end)

    if missing != [] do
      {:error, {:missing, missing}}
    else
      {:ok, manifest}
    end
  end

  @spec validate(map()) :: {:ok, map()} | {:error, term()}
  def validate(_), do: {:error, :invalid_manifest}

  @spec install(String.t(), String.t()) :: {:ok, String.t()} | {:error, term()}
  def install(source_dir, dest_root) when is_binary(source_dir) and is_binary(dest_root) do
    with {:ok, manifest} <- read_manifest(source_dir),
         {:ok, _} <- validate(manifest) do
      name = manifest["name"]
      dest = Path.join(dest_root, name)
      File.mkdir_p!(dest_root)
      copy_dir(source_dir, dest)
      {:ok, dest}
    end
  end

  defp read_manifest(dir) do
    path = Path.join(dir, "package.json")

    if File.exists?(path) do
      case File.read(path) do
        {:ok, body} -> JSON.decode(body)
        {:error, reason} -> {:error, reason}
      end
    else
      {:error, :no_manifest}
    end
  end

  defp copy_dir(src, dest) do
    File.mkdir_p!(dest)

    src
    |> File.ls!()
    |> Enum.each(fn name ->
      s = Path.join(src, name)
      d = Path.join(dest, name)

      if File.dir?(s) do
        copy_dir(s, d)
      else
        File.cp!(s, d)
      end
    end)
  end
end
