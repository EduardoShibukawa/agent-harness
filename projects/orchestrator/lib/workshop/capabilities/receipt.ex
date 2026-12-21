defmodule Workshop.Capabilities.Receipt do
  @moduledoc """
  Capability call receipts and artifact storage.
  """

  alias Workshop.State.EventLog

  @artifact_threshold 4_096
  @artifact_dir ".storage/orchestrator/artifacts"
  @hash_regex ~r/^[0-9a-f]{64}$/

  @spec store_artifact(term(), String.t()) :: {:ok, String.t()} | {:error, term}
  def store_artifact(result, base_dir) do
    artifact_dir = Path.join([base_dir, @artifact_dir])
    File.mkdir_p!(artifact_dir)

    result_json = JSON.encode!(result)
    hash = blake3_hash(result_json)
    artifact_path = Path.join([artifact_dir, hash])

    case File.write(artifact_path, result_json) do
      :ok -> {:ok, hash}
      {:error, reason} -> {:error, reason}
    end
  end

  @spec maybe_store_artifact(term(), String.t()) ::
          {:ok, {term(), String.t() | nil}} | {:error, term}
  def maybe_store_artifact(result, base_dir) do
    result_json = JSON.encode!(result)
    byte_size = byte_size(result_json)

    if byte_size > @artifact_threshold do
      case store_artifact(result, base_dir) do
        {:ok, hash} -> {:ok, {result, hash}}
        {:error, reason} -> {:error, reason}
      end
    else
      {:ok, {result, nil}}
    end
  end

  @spec load_artifact(String.t(), String.t()) :: {:ok, term} | {:error, term}
  def load_artifact(hash, base_dir) do
    unless Regex.match?(@hash_regex, hash) do
      {:error, :invalid_hash}
    else
      artifact_path = Path.join([base_dir, @artifact_dir, hash])

      case File.read(artifact_path) do
        {:ok, content} ->
          case JSON.decode(content) do
            {:ok, term} -> {:ok, term}
            {:error, reason} -> {:error, {:json_decode, reason}}
          end

        {:error, reason} ->
          {:error, reason}
      end
    end
  end

  @spec log_call(
          atom() | pid(),
          String.t(),
          String.t(),
          String.t(),
          non_neg_integer(),
          map(),
          :ok | {:error, String.t()},
          String.t()
        ) :: {:ok, map} | {:error, term}
  def log_call(nil, _actor, _task_id, _cap_name, _version, _args, _status, _receipt_hash),
    do: {:ok, %{}}

  def log_call(event_log_pid, actor, task_id, cap_name, version, args, status, receipt_hash) do
    args_digest = args_digest(args)

    status_atom =
      case status do
        :ok -> :ok
        {:error, _} -> :error
      end

    payload = %{
      actor: actor,
      task_id: task_id,
      capability: cap_name,
      version: version,
      args_digest: args_digest,
      status: status_atom,
      receipt_hash: receipt_hash
    }

    case EventLog.read_stream("capability.calls", event_log_pid) do
      {:ok, events} ->
        EventLog.append(
          "capability.calls",
          length(events),
          "capability.called",
          payload,
          %{actor: actor},
          event_log_pid
        )

      {:error, _} ->
        EventLog.append(
          "capability.calls",
          0,
          "capability.called",
          payload,
          %{actor: actor},
          event_log_pid
        )
    end
  end

  @spec args_digest(map()) :: String.t()
  defp args_digest(args) do
    # Canonical JSON for deterministic hash
    sorted = Enum.sort(Map.to_list(args), fn {k1, _}, {k2, _} -> k1 <= k2 end)
    json = JSON.encode!(Enum.into(sorted, %{}))

    :crypto.hash(:sha256, json)
    |> Base.encode16(case: :lower)
  end

  @spec blake3_hash(String.t()) :: String.t()
  defp blake3_hash(data) do
    :crypto.hash(:sha256, data)
    |> Base.encode16(case: :lower)
  end
end
