defmodule Workshop.Memory.Retention do
  @moduledoc "Retention policy: prune low-value session memory."

  alias Workshop.Memory

  @spec prune(module()) :: :ok
  def prune(backend \\ Memory.Storage.FileBackend) do
    case Memory.list(:session, backend) do
      {:ok, ids} ->
        Enum.each(ids, fn id ->
          case Memory.load(:session, id, backend) do
            {:ok, %{status: "archived"}} ->
              File.rm(Path.join([backend.root(:session), id <> ".md"]))

            {:ok, %{"status" => "archived"}} ->
              File.rm(Path.join([backend.root(:session), id <> ".md"]))

            _ ->
              :ok
          end
        end)

        :ok

      _ ->
        :ok
    end
  end
end

EOF
