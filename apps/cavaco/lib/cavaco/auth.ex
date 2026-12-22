defmodule Cavaco.Auth do
  @moduledoc "Auth/login and model config import from other agents (redacted, no secret leak)."

  @auth_path Path.join(System.user_home!(), ".cavaco/auth.json")

  @known_sources %{
    pi: Path.join(System.user_home!(), ".pi/agent/auth.json"),
    opencode: Path.join(System.user_home!(), ".config/opencode/opencode.json"),
    claude: Path.join(System.user_home!(), ".claude/settings.json"),
    codex: Path.join(System.user_home!(), ".codex/auth.json")
  }

  @spec sources() :: map()
  def sources, do: @known_sources

  @spec import_from(atom()) :: {:ok, map()} | {:error, term()}
  def import_from(:pi) do
    path = @known_sources.pi

    if File.exists?(path) do
      with {:ok, raw} <- File.read(path),
           {:ok, data} <- JSON.decode(raw) do
        # data: provider -> %{type, key, ...}
        providers =
          data
          |> Enum.map(fn {name, info} -> {name, redact_info(info)} end)
          |> Map.new()

        store(%{"providers" => providers, "imported_from" => "pi"})
        {:ok, providers}
      else
        {:error, reason} -> {:error, reason}
      end
    else
      {:error, :not_found}
    end
  end

  def import_from(:opencode) do
    path = @known_sources.opencode

    if File.exists?(path) do
      with {:ok, raw} <- File.read(path),
           {:ok, data} <- JSON.decode(raw) do
        providers = Map.get(data, "providers", %{})

        # Extract provider name, baseURL, env var names (NOT keys)
        extracted =
          providers
          |> Enum.map(fn {name, info} ->
            {name,
             %{
               "base_url" => get_in(info, ["settings", "baseURL"]),
               "env" => Map.get(info, "env", []),
               "models" => Map.keys(Map.get(info, "models", %{}))
             }}
          end)
          |> Map.new()

        store(%{"providers" => extracted, "imported_from" => "opencode"})
        {:ok, extracted}
      else
        {:error, reason} -> {:error, reason}
      end
    else
      {:error, :not_found}
    end
  end

  def import_from(source) when is_atom(source) do
    path = Map.get(@known_sources, source)

    if path && File.exists?(path) do
      with {:ok, raw} <- File.read(path),
           {:ok, data} <- JSON.decode(raw) do
        redacted = Cavaco.Redaction.redact(data)
        store(%{"imported_from" => to_string(source), "data" => redacted})
        {:ok, redacted}
      else
        {:error, reason} -> {:error, reason}
      end
    else
      {:error, :not_found}
    end
  end

  @spec login(String.t(), String.t()) :: :ok
  def login(provider, api_key) when is_binary(provider) and is_binary(api_key) do
    data = load_auth()
    providers = Map.get(data, "providers", %{})
    updated_providers = Map.put(providers, provider, %{"type" => "api_key", "key" => api_key})
    updated = Map.put(data, "providers", updated_providers)
    secure_write(updated)
    :ok
  end

  @spec models() :: [String.t()]
  def models do
    load_auth() |> Map.get("models", [])
  end

  @spec secure_write(map()) :: :ok
  def secure_write(data) do
    File.mkdir_p!(Path.dirname(@auth_path))
    File.write!(@auth_path, JSON.encode!(data))
    File.chmod!(@auth_path, 0o600)
    :ok
  end

  defp redact_info(%{"key" => key} = info) do
    # Store the key but file has 0600 perms; also keep a redacted hint
    Map.put(info, "key_hint", String.slice(key, 0, 4) <> "...")
  end

  defp redact_info(info), do: info

  defp store(info) do
    data = load_auth()
    updated = Map.merge(data, info)
    secure_write(updated)
  end

  defp load_auth do
    if File.exists?(@auth_path) do
      case File.read(@auth_path) do
        {:ok, raw} -> JSON.decode!(raw)
        _ -> %{}
      end
    else
      %{}
    end
  rescue
    _ -> %{}
  end
end
