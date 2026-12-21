defmodule Workshop.Channel.Token do
  @moduledoc """
  Per-dispatch single-use channel token: mint, then consume atomically.

  A token is 32 random bytes (hex). It is never used as a filename: each token
  has one JSON file named by `sha256(token)` under the channel token dir, holding
  its claims, expiry and `used_at_ms`. Consuming renames that file to
  `<hash>.used`, so a concurrent replay loses the rename and is denied.
  """

  @valid_job_kinds ["sandbox.denial_suite"]
  @default_ttl_ms 300_000
  @default_dir Path.expand("~/Library/Application Support/hkit/channel/tokens")

  @type claims :: %{
          task_id: String.t(),
          role: String.t(),
          dispatch_id: String.t(),
          job_kinds: [String.t()]
        }

  @type request_claims :: %{task_id: String.t(), role: String.t(), kind: String.t()}

  @spec mint(claims(), keyword()) :: {:ok, String.t()} | {:error, atom()}
  def mint(claims, opts \\ []) do
    with {:ok, stored} <- validate_claims(claims) do
      token = :crypto.strong_rand_bytes(32) |> Base.encode16(case: :lower)
      path = token_path(token, opts)
      dir = Path.dirname(path)
      File.mkdir_p!(dir)
      File.chmod!(dir, 0o700)

      record = %{
        "claims" => stored,
        "expires_at_ms" => now_ms(opts) + Keyword.get(opts, :ttl_ms, @default_ttl_ms),
        "used_at_ms" => nil
      }

      File.write!(path, JSON.encode!(record))
      File.chmod!(path, 0o600)
      {:ok, token}
    end
  end

  @spec consume(String.t(), request_claims(), keyword()) :: :ok | {:error, atom()}
  def consume(token, request_claims, opts \\ []) do
    path = token_path(token, opts)
    used_path = path <> ".used"

    cond do
      File.exists?(used_path) -> {:error, :CHANNEL_TOKEN_REPLAYED}
      not File.exists?(path) -> {:error, :CHANNEL_TOKEN_INVALID}
      true -> consume_file(path, used_path, request_claims, opts)
    end
  end

  defp consume_file(path, used_path, request_claims, opts) do
    record = path |> File.read!() |> JSON.decode!()

    cond do
      record["used_at_ms"] != nil -> {:error, :CHANNEL_TOKEN_REPLAYED}
      expired?(record, opts) -> {:error, :CHANNEL_TOKEN_EXPIRED}
      not in_scope?(record["claims"], request_claims) -> {:error, :CHANNEL_TOKEN_SCOPE}
      File.rename(path, used_path) == :ok -> :ok
      true -> {:error, :CHANNEL_TOKEN_REPLAYED}
    end
  end

  defp validate_claims(claims) do
    task_id = fetch(claims, :task_id)
    role = fetch(claims, :role)
    dispatch_id = fetch(claims, :dispatch_id)
    job_kinds = fetch(claims, :job_kinds)

    cond do
      not present?(task_id) ->
        {:error, :CHANNEL_TOKEN_INVALID}

      not present?(role) ->
        {:error, :CHANNEL_TOKEN_INVALID}

      not present?(dispatch_id) ->
        {:error, :CHANNEL_TOKEN_INVALID}

      not is_list(job_kinds) or job_kinds == [] ->
        {:error, :CHANNEL_TOKEN_SCOPE}

      not Enum.all?(job_kinds, &(&1 in @valid_job_kinds)) ->
        {:error, :CHANNEL_TOKEN_SCOPE}

      true ->
        {:ok,
         %{
           "task_id" => task_id,
           "role" => role,
           "dispatch_id" => dispatch_id,
           "job_kinds" => job_kinds
         }}
    end
  end

  defp in_scope?(stored, request) do
    fetch(stored, :task_id) == fetch(request, :task_id) and
      fetch(stored, :role) == fetch(request, :role) and
      fetch(request, :kind) in fetch(stored, :job_kinds)
  end

  defp expired?(record, opts), do: now_ms(opts) >= record["expires_at_ms"]

  defp token_path(token, opts) do
    hash = :crypto.hash(:sha256, token) |> Base.encode16(case: :lower)
    Path.join(dir(opts), hash)
  end

  defp dir(opts) do
    Keyword.get(opts, :dir) ||
      Application.get_env(:workshop, :channel_token_dir) ||
      @default_dir
  end

  defp now_ms(opts), do: Keyword.get(opts, :now_ms, System.system_time(:millisecond))

  defp present?(value), do: is_binary(value) and value != ""

  defp fetch(map, key), do: Map.get(map, key) || Map.get(map, Atom.to_string(key))
end
