defmodule Workshop.Verify.AcVerifier do
  @moduledoc "Independent AC recipe verifier with tree-bound receipts."

  @type task :: %{task_id: String.t(), acs: [map()], actor: String.t() | nil}
  @type ac :: %{id: String.t(), recipe: String.t()}
  @type result :: %{
          task_id: String.t(),
          ac_results: [ac_result()],
          done: done_result(),
          tree_hash: String.t(),
          receipt_hash: String.t() | nil
        }
  @type ac_result :: %{
          ac_id: String.t(),
          exit_code: integer(),
          tests_run: non_neg_integer(),
          output_digest: String.t(),
          verdict: :pass | :fail | :error,
          error: String.t() | nil
        }
  @type done_result :: %{
          verdict: :pass | :fail,
          receipt_hash: String.t(),
          tree_hash: String.t(),
          git_sha: String.t()
        }

  @runners ~w(mix test cargo test uv run pytest hkit verify bun test)

  @spec verify(task(), String.t(), String.t()) ::
          {:ok, result()}
          | {:error,
             :same_actor
             | :tree_hash_error
             | :recipe_not_allowlisted
             | :ac_errors
             | :tree_hash_mismatch
             | term}
  def verify(task, worktree, verifier) do
    with {:ok, _} <- check_actor(task, verifier),
         {:ok, h1} <- tree_hash(worktree),
         {:ok, acs} <- run_recipes(task.acs, worktree),
         {:ok, _} <- check_no_skip(worktree),
         {:ok, h2} <- tree_hash(worktree),
         {:ok, done} <- check_done(acs, h1, h2, worktree) do
      {:ok,
       %{
         task_id: task.task_id,
         ac_results: acs,
         done: done,
         tree_hash: h2,
         receipt_hash: done.receipt_hash
       }}
    else
      {:error, r} -> {:error, r}
    end
  end

  defp check_actor(t, v),
    do: if(Map.get(t, :actor) == v, do: {:error, :same_actor}, else: {:ok, :ok})

  defp tree_hash(w) do
    case System.cmd("git", ["write-tree"], cd: w) do
      {h, 0} -> {:ok, String.trim(h)}
      {o, c} -> {:error, :tree_hash_error, "git write-tree #{c}: #{o}"}
    end
  end

  defp run_recipes(acs, w) do
    Enum.reduce_while(acs, [], fn ac, acc ->
      case run_one(ac, w) do
        {:ok, r} ->
          {:cont, [r | acc]}

        {:error, :recipe_not_allowlisted} ->
          {:halt, {:error, :recipe_not_allowlisted}}

        {:error, e} ->
          {:cont,
           [
             %{
               ac_id: ac.id,
               exit_code: -1,
               tests_run: 0,
               output_digest: "",
               verdict: :error,
               error: inspect(e)
             }
             | acc
           ]}
      end
    end)
    |> (fn
          {:error, e} -> {:error, e}
          rs -> {:ok, Enum.reverse(rs)}
        end).()
  end

  defp run_one(ac, w) do
    if not allowlisted?(ac.recipe) do
      {:error, :recipe_not_allowlisted}
    else
      case run_cmd(ac.recipe, w) do
        {:ok, {out, code}} ->
          tr = parse_count(out, ac.recipe)
          dg = digest(out)
          vd = if code != 0 or tr == 0, do: :fail, else: :pass

          {:ok,
           %{
             ac_id: ac.id,
             exit_code: code,
             tests_run: tr,
             output_digest: dg,
             verdict: vd,
             error: if(vd == :fail, do: "fail", else: nil)
           }}

        {:error, e} ->
          {:error, e}
      end
    end
  end

  defp allowlisted?(r), do: Enum.any?(@runners, &String.starts_with?(r, &1))

  defp run_cmd(r, w) do
    [bin | args] = String.split(r, " ", trim: true)
    task = Task.async(fn -> System.cmd(bin, args, cd: w, stderr_to_stdout: true) end)

    case Task.yield(task, 120_000) do
      {:ok, {o, c}} when is_integer(c) ->
        {:ok, {o, c}}

      nil ->
        Task.shutdown(task, :brutal_kill)
        {:error, {:timeout, "timeout"}}

      {:exit, e} ->
        {:error, {:cmd_fail, e}}
    end
  end

  defp parse_count(out, r) do
    cond do
      String.starts_with?(r, "mix test") -> parse_mix(out)
      String.starts_with?(r, "cargo test") -> parse_cargo(out)
      String.starts_with?(r, "uv run pytest") -> parse_pytest(out)
      String.starts_with?(r, "hkit verify") -> parse_hkit(out)
      String.starts_with?(r, "bun test") -> parse_bun(out)
      true -> 0
    end
  end

  defp parse_mix(o) do
    Enum.reduce_while([~r/Result:\s*(\d+)\s+passed/i, ~r/(\d+)\s+tests?\b/i], 0, fn p, a ->
      case Regex.run(p, o) do
        [_, c] -> {:halt, String.to_integer(c)}
        _ -> {:cont, a}
      end
    end)
  end

  defp parse_cargo(o) do
    case Regex.run(~r/test result:.*?(\d+)\s+passed/i, o) do
      [_, c] -> String.to_integer(c)
      _ -> 0
    end
  end

  defp parse_pytest(o) do
    case Regex.run(~r/(\d+)\s+passed/i, o) do
      [_, c] -> String.to_integer(c)
      _ -> 0
    end
  end

  defp parse_hkit(o) do
    case JSON.decode(o) do
      {:ok, %{"tests_run" => n}} when is_integer(n) -> n
      _ -> 0
    end
  end

  defp parse_bun(o) do
    case Regex.run(~r/(\d+)\s+pass/i, o) do
      [_, c] -> String.to_integer(c)
      _ -> 0
    end
  end

  defp digest(d),
    do: :crypto.hash(:sha256, d) |> Base.encode16(case: :lower) |> String.slice(0, 16)

  defp check_no_skip(w) do
    Enum.reduce_while(
      ~w(@tag :skip #[ignore] pytest.mark.skip .skip( test.skip),
      {:ok, :ok},
      fn p, _ ->
        case System.cmd("git", ["diff", "HEAD", "--", "*test*", "*_test*", "*Test*"], cd: w) do
          {d, 0} ->
            if String.contains?(d, p),
              do: {:halt, {:error, :tests_skipped, "skip: #{p}"}},
              else: {:cont, {:ok, :ok}}

          {_, c} ->
            {:halt, {:error, :git_diff_failed, "git diff #{c}"}}
        end
      end
    )
  end

  defp check_done(acs, h1, h2, w) do
    if h1 != h2, do: {:error, :tree_hash_mismatch}
    if Enum.any?(acs, &(&1.verdict == :error)), do: {:error, :ac_errors}
    all = Enum.all?(acs, &(&1.verdict == :pass))

    rh =
      case File.read(Path.join([w, ".storage", "receipts", "latest.json"])) do
        {:ok, c} ->
          case JSON.decode(c) do
            {:ok, %{"receipt_hash" => h}} -> h
            _ -> nil
          end

        _ ->
          nil
      end

    gs =
      case System.cmd("git", ["rev-parse", "HEAD"], cd: w) do
        {s, 0} -> String.trim(s)
        _ -> ""
      end

    {:ok,
     %{verdict: if(all, do: :pass, else: :fail), receipt_hash: rh, tree_hash: h2, git_sha: gs}}
  end
end
