defmodule Workshop.Memory.Storage do
  @moduledoc "Storage port for OKF bundles (file backend default)."

  @callback root(scope :: atom()) :: String.t()
  @callback write(scope :: atom(), id :: String.t(), content :: String.t()) ::
              :ok | {:error, term()}
  @callback read(scope :: atom(), id :: String.t()) :: {:ok, String.t()} | {:error, term()}
  @callback list(scope :: atom()) :: {:ok, [String.t()]} | {:error, term()}

  defmodule FileBackend do
    @moduledoc "File backend: one .md file per bundle under <root>/<scope>/."
    @behaviour Workshop.Memory.Storage

    @spec root(atom()) :: String.t()
    def root(scope) when is_atom(scope) do
      base = Application.get_env(:workshop, :memory_root, ".storage/memory")
      Path.join([base, to_string(scope)])
    end

    @spec write(atom(), String.t(), String.t()) :: :ok | {:error, term()}
    def write(scope, id, content) when is_atom(scope) and is_binary(id) and is_binary(content) do
      dir = root(scope)
      File.mkdir_p!(dir)
      File.write(Path.join(dir, id <> ".md"), content)
    end

    @spec read(atom(), String.t()) :: {:ok, String.t()} | {:error, term()}
    def read(scope, id) when is_atom(scope) and is_binary(id) do
      path = Path.join(root(scope), id <> ".md")
      File.read(path)
    end

    @spec list(atom()) :: {:ok, [String.t()]} | {:error, term()}
    def list(scope) when is_atom(scope) do
      dir = root(scope)

      if File.dir?(dir) do
        files =
          File.ls!(dir)
          |> Enum.filter(&String.ends_with?(&1, ".md"))
          |> Enum.map(&String.trim_trailing(&1, ".md"))

        {:ok, files}
      else
        {:ok, []}
      end
    end
  end
end

EOF
