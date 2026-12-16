defmodule Workshop.Capabilities.Receipt do
  alias Workshop.State.EventLog

  @thresh 4096
  @dir ".storage/orchestrator/artifacts"
  @rx ~r/^[0-9a-f]{64}$/

  def store_artifact(r, b) do
    d = Path.join([b, @dir])
    File.mkdir_p!(d)
    h = blake3(JSON.encode!(r))

    case File.write(Path.join([d, h]), JSON.encode!(r)) do
      :ok -> {:ok, h}
      {:error, e} -> {:error, e}
    end
  end

  def maybe_store(r, b) do
    if byte_size(JSON.encode!(r)) > @thresh, do: store_artifact(r, b), else: {:ok, {r, nil}}
  end

  def load(h, b) do
    if Regex.match?(@rx, h) do
      with {:ok, c} <- File.read(Path.join([b, @dir, h])),
           {:ok, t} <- JSON.decode(c) do
        {:ok, t}
      else
        _ -> {:error, :not_found}
      end
    else
      {:error, :invalid_hash}
    end
  end

  def log(pid, actor, tid, cap, ver, args, status, rh) do
    p = %{
      actor: actor,
      task_id: tid,
      capability: cap,
      version: ver,
      args_digest: digest(args),
      status: if(status == :ok, do: :ok, else: :error),
      receipt_hash: rh
    }

    case EventLog.read_stream("capability.calls", pid) do
      {:ok, ev} ->
        EventLog.append(
          "capability.calls",
          length(ev),
          "capability.called",
          p,
          %{actor: actor},
          pid
        )

      _ ->
        EventLog.append("capability.calls", 0, "capability.called", p, %{actor: actor}, pid)
    end
  end

  defp digest(a) do
    :crypto.hash(
      :sha256,
      JSON.encode!(Enum.into(Enum.sort(Map.to_list(a), fn {k1, _}, {k2, _} -> k1 <= k2 end), %{}))
    )
    |> Base.encode16(case: :lower)
  end

  defp blake3(d), do: :crypto.hash(:sha256, d) |> Base.encode16(case: :lower)
end
