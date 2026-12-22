defmodule Cavaco.Secrets do
  @moduledoc """
  Runtime provider key resolution (P0-6).

  Keys are never copied to disk, never put into argv and never echoed in logs
  or errors. Resolution order for a provider:

    1. environment — `OPENAI_API_KEY` (+ `OPENAI_API_BASE` when set);
    2. macOS Keychain — `security find-generic-password -s <service> -w`, read
       from the command's stdout only (the key never appears in argv). The
       command is injectable so tests never shell out to `security`;
    3. the Pi auth file — `~/.pi/agent/auth.json` (read-only, top-level
       providers with `%{"type" => ..., "key" => ...}`; OAuth entries without a
       `key` are ignored);
    4. the opencode auth file — `~/.local/share/opencode/auth.json`, when present.

  Paths and the keychain command are read from the process dictionary so tests
  can point at a temp HOME (`CAVACO_PI_AUTH_PATH`, `CAVACO_OPENCODE_AUTH_PATH`,
  `CAVACO_KEYCHAIN_CMD`).

  The model prefix selects the provider (`nvidia/...` -> nvidia,
  `openrouter/...` -> openrouter). The prefix is stripped from the model name
  because the upstream APIs do not want it.

  `local/...` is a server on this machine (the llm-homelab `serve`). Its base
  URL comes from `CAVACO_LOCAL_BASE_URL` (default `http://127.0.0.1:8000/v1`)
  and must point at loopback; any other URL is refused with
  `{:error, {:local_base_url_not_loopback, url}}`. No key store is read for it:
  the key is the placeholder `local`.
  """

  @type provider :: atom() | String.t()

  @known_providers ~w(nvidia openrouter opencode local)

  @base_urls %{
    "nvidia" => "https://integrate.api.nvidia.com/v1",
    "openrouter" => "https://openrouter.ai/api/v1"
  }

  @keychain_services %{
    "openrouter" => "openrouter_api_key",
    "nvidia" => "nvidia_api_key",
    "opencode" => "opencode_api_key"
  }

  @keychain_default_cmd ~w(security find-generic-password)

  @doc "Providers with a known base URL."
  @spec known_providers() :: [String.t()]
  def known_providers, do: @known_providers

  @doc """
  Resolves the key and base URL for a provider.

  Returns `{:ok, %{key: key, base_url: url, provider: provider}}`,
  `{:error, :no_key}` or `{:error, {:unsupported_provider, name}}`.

  Options:
    * `:api_key` — use this key instead of `OPENAI_API_KEY` from the env
    * `:keychain_cmd` — command (as a list) used for keychain lookup,
      overriding `CAVACO_KEYCHAIN_CMD` and the process dictionary
  """
  @spec resolve(provider(), keyword()) ::
          {:ok, map()}
          | {:error, :no_key}
          | {:error, {:unsupported_provider, String.t()}}
          | {:error, {:local_base_url_not_loopback, String.t() | nil}}
  def resolve(provider, opts \\ []) do
    name = normalize(provider)

    cond do
      name == "local" and base_url(name) == nil ->
        {:error, {:local_base_url_not_loopback, System.get_env("CAVACO_LOCAL_BASE_URL")}}

      base_url(name) == nil ->
        {:error, {:unsupported_provider, name}}

      name == "local" ->
        resolve_ok("local", name, "local")

      key = from_env(opts) ->
        resolve_ok("env", name, key)

      key = from_keychain(name, opts) ->
        resolve_ok("keychain", name, key)

      key = from_pi_auth(name) ->
        resolve_ok("pi-auth", name, key)

      key = from_opencode_auth(name) ->
        resolve_ok("opencode-auth", name, key)

      true ->
        {:error, :no_key}
    end
  end

  # Log which source resolved a provider (never the key itself) so a silent
  # fallback is visible in the logs. A provider without a configured base URL
  # is unsupported: fail before any HTTP request is built with a nil URL.
  defp resolve_ok(source, name, key) do
    require Logger

    Logger.info("[cavaco.secrets] provider #{name} key resolved from #{source}")

    case base_url(name) do
      nil ->
        {:error, {:unsupported_provider, name}}

      url ->
        {:ok, %{key: key, base_url: url, provider: name}}
    end
  end

  @doc """
  Maps a model name to `{provider, api_model}` by stripping the provider prefix
  the upstream API does not want. Models without a known prefix are returned
  unchanged with provider `nil`.
  """
  @spec split_model(String.t()) :: {provider() | nil, String.t()}
  def split_model(model) when is_binary(model) do
    case String.split(model, "/", parts: 2) do
      [first, rest] when first in @known_providers and rest != "" -> {first, rest}
      _ -> {nil, model}
    end
  end

  @doc """
  Resolves credentials for a model name.

  Returns `{:ok, %{key: key, base_url: url, model: api_model}}` or
  `{:error, :no_key}`.
  """
  @spec resolve_model(String.t()) ::
          {:ok, map()}
          | {:error, :no_key}
          | {:error, {:unsupported_provider, atom() | String.t()}}
          | {:error, {:local_base_url_not_loopback, String.t() | nil}}
  def resolve_model(model) when is_binary(model) do
    case split_model(model) do
      {provider, api_model} ->
        provider = provider || default_provider()

        case resolve(provider) do
          {:ok, %{key: key, base_url: base_url}} ->
            {:ok, %{key: key, base_url: base_url, model: api_model}}

          error ->
            error
        end
    end
  end

  @doc """
  Error tuple for a missing key. Never contains a key or any request material.
  """
  @spec no_key_error(provider() | nil) :: {:error, String.t()}
  def no_key_error(provider) do
    where =
      [pi_auth_path(), opencode_auth_path()]
      |> Enum.filter(&File.exists?/1)
      |> Enum.map(&Path.relative_to(&1, System.user_home!()))
      |> Enum.join(", ")

    hint =
      if where == "" do
        "set OPENAI_API_KEY or store it in the macOS Keychain"
      else
        "set OPENAI_API_KEY, store it in the macOS Keychain or add it to #{where}"
      end

    name = provider && normalize(provider)

    {:error,
     "no API key for provider #{name || "?"}: #{hint}; key is never logged or written to disk"}
  end

  @doc """
  Bearer header line for callers that must hand credentials to an external
  process through a file (e.g. `curl -H @<file>`) instead of argv.

  The returned string is secret material: it is only ever written to a 0600
  file that is deleted right after the call, and never logged.
  """
  @spec bearer_header(String.t()) :: String.t()
  def bearer_header(key) when is_binary(key), do: "Authorization: Bearer " <> key

  @doc """
  Redacts a key-shaped token (`sk-...`, `nvapi-...`, JWT) from text, including
  a provider's masked echo of a key (`nvapi-8i****AMtR`).
  """
  @spec redact(String.t()) :: String.t()
  def redact(text) when is_binary(text) do
    ~r/\b(?:sk|nvapi|pplx|xai|gsk)-[A-Za-z0-9_\-*]{6,}/
    |> Regex.replace(text, "<redacted>")
    |> then(&Regex.replace(~r/eyJ[A-Za-z0-9_\-]{10,}\.[A-Za-z0-9_\-]{10,}/, &1, "<redacted>"))
  end

  def redact(other), do: other

  @doc """
  Redacts the exact resolved key value (any format) from `text`, replacing it
  with "[REDACTED]", then applies pattern-based redaction. Use this on error
  tuples and log lines that may contain upstream response bodies or curl output
  where the key may not match a known prefix pattern.
  """
  @spec redact(String.t(), String.t()) :: String.t()
  def redact(text, key) when is_binary(text) and is_binary(key) do
    text
    |> String.replace(key, "[REDACTED]")
    |> redact()
  end

  def redact(text, _key), do: redact(text)

  defp normalize(nil), do: nil
  defp normalize(name) when is_atom(name), do: name |> Atom.to_string() |> normalize()

  defp normalize(name) when is_binary(name) do
    name
    |> String.split("/")
    |> List.first()
    |> String.downcase()
  end

  @doc "Error for a `local/...` base URL that is not loopback; no request is made."
  @spec local_url_error(String.t() | nil) :: {:error, String.t()}
  def local_url_error(url) do
    message = "CAVACO_LOCAL_BASE_URL must be http on 127.0.0.1 or localhost, got #{inspect(url)}"
    {:error, message <> "; no request made"}
  end

  defp base_url("local"), do: local_base_url()
  defp base_url(name), do: Map.get(@base_urls, name)

  @default_local_base_url "http://127.0.0.1:8000/v1"

  # Only loopback: the local provider sends a placeholder key and must never
  # reach another host by a mistyped or injected URL.
  defp local_base_url do
    url = trim(System.get_env("CAVACO_LOCAL_BASE_URL")) || @default_local_base_url

    case URI.parse(url) do
      %URI{scheme: "http", host: host, userinfo: nil} when host in ["127.0.0.1", "localhost"] ->
        String.trim_trailing(url, "/")

      _ ->
        nil
    end
  end

  defp default_provider, do: "openrouter"

  defp from_env(opts) do
    trim(Keyword.get(opts, :api_key, System.get_env("OPENAI_API_KEY")))
  end

  defp from_keychain(name, opts) do
    cmd = keyword_keychain_cmd(opts) || keychain_cmd()
    service = Map.get(@keychain_services, name)

    if cmd && service do
      case System.cmd(Enum.at(cmd, 0), Enum.slice(cmd, 1..-1//1) ++ ["-s", service, "-w"],
             stderr_to_stdout: false
           ) do
        {out, 0} -> trim(out)
        _ -> nil
      end
    end
  rescue
    _ -> nil
  catch
    _, _ -> nil
  end

  defp from_pi_auth(name), do: auth_key(pi_auth_path(), name)
  defp from_opencode_auth(name), do: auth_key(opencode_auth_path(), name)

  # Read-only: the auth file is never modified, copied or written to.
  defp auth_key(path, name) do
    with true <- File.exists?(path),
         {:ok, raw} <- File.read(path),
         {:ok, data} when is_map(data) <- JSON.decode(raw),
         %{key: key} <- data |> Map.get(name, %{}) |> sanitize(),
         key <- trim(key) do
      key
    else
      _ -> nil
    end
  rescue
    _ -> nil
  end

  defp sanitize(%{"key" => key}) when is_binary(key), do: %{key: key}
  defp sanitize(_), do: nil

  defp trim(nil), do: nil
  defp trim(value), do: String.trim(value) |> empty_to_nil()

  defp empty_to_nil(""), do: nil
  defp empty_to_nil(value), do: value

  defp pi_auth_path, do: setting(:pi_auth_path, "CAVACO_PI_AUTH_PATH", ".pi/agent/auth.json")

  defp opencode_auth_path,
    do:
      setting(:opencode_auth_path, "CAVACO_OPENCODE_AUTH_PATH", ".local/share/opencode/auth.json")

  defp keyword_keychain_cmd(opts) do
    case Keyword.get(opts, :keychain_cmd, Process.get(:cavaco_keychain_cmd)) do
      nil -> nil
      cmd -> cmd
    end
  end

  defp keychain_cmd do
    case Process.get(:cavaco_keychain_cmd) do
      nil ->
        case System.get_env("CAVACO_KEYCHAIN_CMD") do
          nil -> @keychain_default_cmd
          "" -> nil
          cmd -> String.split(cmd)
        end

      cmd ->
        cmd
    end
  end

  defp setting(key, env_var, relative_path) do
    case Process.get(:"#{key}") do
      nil ->
        case System.get_env(env_var) do
          nil -> Path.join(System.user_home!(), relative_path)
          "" -> nil
          path -> path
        end

      path ->
        path
    end
  end
end
