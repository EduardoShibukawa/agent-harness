defmodule Workshop.Memory.Export do
  @moduledoc "OKF export/import between roots."

  alias Workshop.Memory

  @spec export(atom(), String.t(), module()) :: :ok | {:error, term()}
  def export(scope, dest_dir, backend \\ Memory.Storage.FileBackend) when is_atom(scope) do
    case Memory.list(scope, backend) do
      {:ok, ids} ->
        File.mkdir_p!(dest_dir)

        Enum.each(ids, fn id ->
          case Memory.load(scope, id, backend) do
            {:ok, _} ->
              {:ok, text} = backend.read(scope, id)
              File.write(Path.join(dest_dir, id <> ".md"), text)

            _ ->
              :ok
          end
        end)

        :ok

      {:error, e} ->
        {:error, e}
    end
  end

  @spec import_dir(atom(), String.t(), module()) :: :ok | {:error, term()}
  def import_dir(scope, src_dir, backend \\ Memory.Storage.FileBackend) when is_atom(scope) do
    files = File.ls!(src_dir) |> Enum.filter(&String.ends_with?(&1, ".md"))

    Enum.each(files, fn f ->
      id = String.trim_trailing(f, ".md")
      content = File.read!(Path.join(src_dir, f))
      backend.write(scope, id, content)
    end)

    :ok
  end
end

EOF
