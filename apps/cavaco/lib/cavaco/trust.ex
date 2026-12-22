defmodule Cavaco.Trust do
  @moduledoc """
  Per-folder trust list stored as JSON under the user root.

  The trust file lives at `<user_root>/trust.json` and holds
  `%{"trusted" => [<folder paths>]}`. A folder is trusted when it appears
  in the list or when one of its ancestors does; untrusted folders cannot
  load project config (see `Cavaco.Config.resolve/3` with
  `trust_project: false`).

  Every function takes an explicit path — there is no global state — and
  the pure list functions (`trusted?/2`, `add/2`, `remove/2`) never touch
  the filesystem.
  """

  @type trusted :: [String.t()]

  @doc "Path of the trust file under a user root."
  @spec file_path(String.t()) :: String.t()
  def file_path(user_root), do: Path.join(user_root, "trust.json")

  @doc """
  Loads the trust list from `path`. A missing file yields `{:ok, []}`.
  """
  @spec load(String.t()) :: {:ok, trusted()} | {:error, term()}
  def load(path) do
    case File.read(path) do
      {:ok, body} ->
        case JSON.decode(body) do
          {:ok, %{"trusted" => trusted}} when is_list(trusted) ->
            {:ok, trusted}

          {:ok, _other} ->
            {:error, :invalid_trust_file}

          _error ->
            {:error, :invalid_json}
        end

      {:error, :enoent} ->
        {:ok, []}

      {:error, reason} ->
        {:error, reason}
    end
  end

  @doc """
  Writes the trust list to `path` as JSON, creating parent directories.
  """
  @spec store(String.t(), trusted()) :: :ok | {:error, term()}
  def store(path, trusted) when is_list(trusted) do
    with :ok <- File.mkdir_p(Path.dirname(path)) do
      File.write(path, JSON.encode!(%{"trusted" => Enum.uniq(trusted)}))
    end
  end

  @doc """
  Returns `true` when `folder` is trusted: it matches an entry exactly or
  sits under a trusted ancestor.
  """
  @spec trusted?(String.t(), trusted()) :: boolean()
  def trusted?(folder, trusted) when is_list(trusted) do
    folder = Path.expand(folder)

    Enum.any?(trusted, fn entry ->
      entry = Path.expand(entry)
      folder == entry or String.starts_with?(folder, entry <> "/")
    end)
  end

  @doc "Adds `folder` to the trust list (idempotent, order-preserving)."
  @spec add(trusted(), String.t()) :: trusted()
  def add(trusted, folder) when is_list(trusted) do
    if folder in trusted, do: trusted, else: trusted ++ [folder]
  end

  @doc "Removes `folder` from the trust list."
  @spec remove(trusted(), String.t()) :: trusted()
  def remove(trusted, folder) when is_list(trusted) do
    Enum.reject(trusted, &(&1 == folder))
  end
end
