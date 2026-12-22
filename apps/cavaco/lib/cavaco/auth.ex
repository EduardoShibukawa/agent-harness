defmodule Cavaco.Auth do
  @moduledoc """
  Non-secret auth preferences (P0-6).

  No credential is ever copied to disk: the plaintext `~/.agent/auth.json` /
  `~/.cavaco/auth.json` store is gone. Only a provider preference (which
  provider to call, non-secret) is persisted, and the key itself is resolved at
  runtime by `Cavaco.Secrets` from env, Keychain or the read-only Pi auth file.

  The Claude settings file and the Codex auth file are not read at all.
  """

  @pref_path Path.join(System.user_home!(), ".cavaco/prefs.json")

  @known_sources %{pi: Path.join(System.user_home!(), ".pi/agent/auth.json")}

  @doc "Auth files we are allowed to look at (read-only, keys resolved by Cavaco.Secrets)."
  @spec sources() :: map()
  def sources, do: @known_sources

  @doc "Providers with a resolvable key in the read-only Pi auth file."
  @spec import_from(atom()) :: {:ok, map()} | {:error, term()}
  def import_from(:pi) do
    path = @known_sources.pi

    with true <- File.exists?(path),
         {:ok, raw} <- File.read(path),
         {:ok, data} when is_map(data) <- JSON.decode(raw) do
      providers =
        data
        |> Enum.filter(fn {_name, info} -> is_map(info) and is_binary(info["key"]) end)
        |> Enum.map(fn {name, _info} -> {name, %{key_source: "pi"}} end)
        |> Map.new()

      {:ok, providers}
    else
      _ -> {:error, :not_found}
    end
  end

  def import_from(source) when is_atom(source), do: {:error, {:unsupported_source, source}}

  @doc "Remembers which provider to call. Takes a provider name, never a key."
  @spec login(String.t(), String.t() | nil) :: :ok
  def login(provider, _api_key \\ nil) when is_binary(provider) do
    write(%{"provider" => provider})
    :ok
  end

  @doc "Stored provider preference (non-secret)."
  @spec models() :: [String.t()]
  def models, do: [Map.get(load(), "provider")] |> Enum.reject(&is_nil/1)
  def model, do: Map.get(load(), "provider")

  @spec secure_write(map()) :: :ok
  def secure_write(data), do: write(data)

  defp write(data) do
    File.mkdir_p!(Path.dirname(@pref_path))
    File.write!(@pref_path, JSON.encode!(data))
    File.chmod!(@pref_path, 0o600)
    :ok
  end

  defp load do
    with true <- File.exists?(@pref_path),
         {:ok, raw} <- File.read(@pref_path),
         {:ok, data} <- JSON.decode(raw) do
      data
    else
      _ -> %{}
    end
  rescue
    _ -> %{}
  end
end
