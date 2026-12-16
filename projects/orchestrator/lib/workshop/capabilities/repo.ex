defmodule Workshop.Capabilities.Repo do
  @max_s 100
  @max_f 1_048_576

  def read_file(wt, v, a) do
    with {:ok, p} <- sp(wt, a), {:ok, c} <- rd(p) do
      {:ok, c, "rf_v#{v}"}
    else
      {:error, :scope_denied} -> {:error, :SCOPE_DENIED, "esc"}
      {:error, :not_found} -> {:error, :INVALID_ARGS, "nf"}
      {:error, :too_large} -> {:error, :INVALID_ARGS, "tl"}
      {:error, e} -> {:error, :INTERNAL, inspect(e)}
    end
  end

  def search(wt, a) do
    q = Map.get(a, "query", "")
    n = min(Map.get(a, "max_results", 50), @max_s)
    if String.trim(q) == "", do: {:error, :INVALID_ARGS, "eq"}, else: grep(wt, q, n)
  end

  def task_get(_wt, a, log) do
    id = Map.get(a, "task_id")

    if is_nil(id) or id == "" do
      {:error, :INVALID_ARGS, "ni"}
    else
      case Workshop.State.EventLog.read_stream(id, log) do
        {:ok, es} ->
          if es == [] do
            {:error, :INVALID_ARGS, "ut"}
          else
            {:ok, %{task_id: id, events: length(es), last_type: List.last(es).type}, "tg_v1"}
          end

        _ ->
          {:error, :INVALID_ARGS, "ut"}
      end
    end
  end

  defp sp(wt, a) do
    p = Map.get(a, "path")

    cond do
      is_nil(p) or p == "" ->
        {:error, :not_found}

      String.starts_with?(p, "/") or String.contains?(p, "..") ->
        {:error, :scope_denied}

      true ->
        fp = Path.expand(Path.join([wt, p]))
        r_root = rp(wt)
        r_fp = rp(fp)

        if String.starts_with?(r_fp, r_root <> "/") or r_fp == r_root do
          case File.stat(fp) do
            {:ok, %File.Stat{type: :regular, size: s}} when s <= @max_f -> {:ok, fp}
            {:ok, %File.Stat{size: s}} when s > @max_f -> {:error, :too_large}
            _ -> {:error, :not_found}
          end
        else
          {:error, :scope_denied}
        end
    end
  end

  defp rp(p) do
    case :file.read_link_all(p) do
      {:ok, r} when is_list(r) -> to_string(r)
      {:ok, r} -> r
      _ -> Path.expand(p)
    end
  end

  defp rd(p) do
    case File.read(p) do
      {:ok, c} -> {:ok, %{content: c, path: p, size: byte_size(c)}}
      e -> e
    end
  end

  defp grep(wt, q, n) do
    case System.cmd("grep", ["-r", "-n", "-I", "-F", "-e", q, "--", "."],
           cd: wt,
           stderr_to_stdout: true
         ) do
      {o, 0} ->
        {:ok,
         o
         |> String.split("\n", trim: true)
         |> Enum.take(n)
         |> Enum.map(fn l ->
           [f, ln | r] = String.split(l, ":", parts: 3)
           %{file: f, line: String.to_integer(ln), match: String.slice(Enum.join(r, ":"), 0, 200)}
         end), "sv1"}

      {_, 1} ->
        {:ok, [], "sv1"}

      {o, c} ->
        {:error, {:grep_failed, c, o}}
    end
  end
end
