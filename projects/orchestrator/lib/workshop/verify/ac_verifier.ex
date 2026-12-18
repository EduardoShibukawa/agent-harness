defmodule Workshop.Verify.AcVerifier do
  @moduledoc "Independent AC recipe verifier with tree-bound receipts."

  @type task :: %{
          task_id: String.t(),
          acs: [map()],
          actor: String.t() | nil
        }
  @type ac :: %{
          id: String.t(),
          recipe: String.t()
        }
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
          working_tree_hash: String.t(),
          tree_hash: String.t(),
          git_sha: String.t()
        }

  @runners ~w(mix test cargo test uv run pytest hkit verify bun test)

  @spec verify(task(), String.t(), String.t(), keyword()) ::
          {:ok, result()}
          | {:error,
             :same_actor
             | :tree_hash_error
             | :recipe_not_allowlisted
             | :ac_errors
             | :tree_hash_mismatch
             | :hkit_fail
             | term}
  def verify(task, worktree, verifier, opts \\ []) do
    with {:ok, _} <- check_actor(task, verifier),
         {:ok, h1} <- working_tree_hash(worktree),
         {:ok, acs} <- run_recipes(task.acs, worktree, verifier, opts),
         {:ok, _} <- check_no_skip(worktree, opts),
         {:ok, h2} <- working_tree_hash(worktree),
         {:ok, done} <- check_done(acs, h1, h2, worktree, verifier, opts) do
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

  defp check_actor(t, v) do
    if Map.get(t, :actor) == v, do: {:error, :same_actor}, else: {:ok, :ok}
  end

  @spec working_tree_hash(String.t()) ::
          {:ok, String.t()} | {:error, :tree_hash_error, String.t()}
  # Compute working tree hash including unstaged changes via temporary index
  # Respects .gitignore: stages tracked file changes with 'add -u', adds untracked non-ignored files
  def working_tree_hash(w) do
    tmp_index = Path.join([System.tmp_dir!(), "git-index-#{:rand.uniform()}"])
    env = [{"GIT_INDEX_FILE", tmp_index}]

    with {:ok, _} <- run_git(["read-tree", "HEAD"], w, env),
         {:ok, _} <- run_git(["add", "-u"], w, env),
         {:ok, _} <- add_untracked_non_ignored(w, env),
         {:ok, hash} <- run_git(["write-tree"], w, env) do
      File.rm(tmp_index)
      {:ok, String.trim(hash)}
    else
      {:error, e} ->
        File.rm(tmp_index)
        {:error, :tree_hash_error, e}
    end
  end

  defp add_untracked_non_ignored(w, env) do
    case System.cmd("git", ["ls-files", "--others", "--exclude-standard"],
           cd: w,
           env: env,
           stderr_to_stdout: true
         ) do
      {out, 0} ->
        files = String.split(out, "\n", trim: true)

        if files != [] do
          run_git(["add", "--"] ++ files, w, env)
        else
          {:ok, :none}
        end

      {out, code} ->
        {:error, "git ls-files failed (#{code}): #{out}"}
    end
  end

  defp run_git(args, w, env) do
    case System.cmd("git", args, cd: w, env: env, stderr_to_stdout: true) do
      {out, 0} -> {:ok, out}
      {out, code} -> {:error, "git #{Enum.join(args, " ")} failed (#{code}): #{out}"}
    end
  end

  defp run_recipes(acs, w, verifier, opts) do
    Enum.reduce_while(acs, [], fn ac, acc ->
      case run_one(ac, w, verifier, opts) do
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

  defp run_one(ac, w, verifier, opts) do
    if not allowlisted?(ac.recipe) do
      {:error, :recipe_not_allowlisted}
    else
      case run_cmd(ac.recipe, w, opts) do
        {:ok, {out, code}} ->
          tr = parse_count(out, ac.recipe)
          dg = digest(out)
          vd = if code != 0 or tr == 0, do: :fail, else: :pass

          result = %{
            ac_id: ac.id,
            exit_code: code,
            tests_run: tr,
            output_digest: dg,
            verdict: vd,
            error: if(vd == :fail, do: "fail", else: nil)
          }

          # Append verify.ac_result event
          append_event(verifier, "verify.ac_result", result)
          {:ok, result}

        {:error, e} ->
          error_result = %{
            ac_id: ac.id,
            exit_code: -1,
            tests_run: 0,
            output_digest: "",
            verdict: :error,
            error: inspect(e)
          }

          append_event(verifier, "verify.ac_result", error_result)
          {:error, e}
      end
    end
  end

  defp allowlisted?(r), do: Enum.any?(@runners, &String.starts_with?(r, &1))

  # Run command via MuonTrap for proper process-group timeout
  defp run_cmd(r, w, opts) do
    [bin | args] = String.split(r, " ", trim: true)
    timeout_ms = Keyword.get(opts, :timeout_ms, 120_000)
    env = [{"PATH", System.get_env("PATH")}, {"HOME", System.get_env("HOME")}]

    case MuonTrap.cmd(bin, args, timeout: timeout_ms, cd: w, env: env, stderr_to_stdout: true) do
      {out, 0} -> {:ok, {out, 0}}
      {out, code} when is_integer(code) -> {:ok, {out, code}}
      {_, :timeout} -> {:error, {:timeout, "timeout after #{timeout_ms}ms"}}
      {out, reason} -> {:error, {:cmd_fail, reason, out}}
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

  defp parse_mix(o),
    do:
      Enum.reduce_while([~r/Result:\s*(\d+)\s+passed/i, ~r/(\d+)\s+tests?\b/i], 0, fn p, a ->
        case Regex.run(p, o) do
          [_, c] -> {:halt, String.to_integer(c)}
          _ -> {:cont, a}
        end
      end)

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

  # Skip detection: diff base...HEAD + uncommitted, only ADDED lines (+), include untracked test files
  defp check_no_skip(w, opts) do
    base = Keyword.get(opts, :base, nil) || get_merge_base(w)
    skip_patterns = ~w(@tag :skip #[ignore] pytest.mark.skip .skip( test.skip)

    Enum.reduce_while(skip_patterns, {:ok, :ok}, fn pattern, _ ->
      # Committed changes since base
      committed_diff = get_diff(w, ["#{base}...HEAD", "--", "*test*", "*_test*", "*Test*"])
      # Uncommitted changes
      uncommitted_diff = get_diff(w, ["HEAD", "--", "*test*", "*_test*", "*Test*"])
      # Untracked test files
      untracked = get_untracked_test_files(w)

      full_diff = committed_diff <> "\n" <> uncommitted_diff <> "\n" <> untracked

      if String.contains?(full_diff, pattern) do
        {:halt, {:error, :tests_skipped, "skip pattern '#{pattern}' found in diff"}}
      else
        {:cont, {:ok, :ok}}
      end
    end)
  end

  defp get_merge_base(w) do
    case System.cmd("git", ["merge-base", "HEAD", "main"], cd: w, stderr_to_stdout: true) do
      {sha, 0} -> String.trim(sha)
      _ -> "HEAD"
    end
  end

  defp get_diff(w, args) do
    case System.cmd("git", ["diff"] ++ args, cd: w, stderr_to_stdout: true) do
      {out, 0} -> out
      _ -> ""
    end
  end

  defp get_untracked_test_files(w) do
    case System.cmd(
           "git",
           ["ls-files", "--others", "--exclude-standard", "--", "*test*", "*_test*", "*Test*"],
           cd: w,
           stderr_to_stdout: true
         ) do
      {out, 0} ->
        Enum.map(String.split(out, "\n", trim: true), fn f ->
          case File.read(Path.join([w, f])) do
            {:ok, content} -> "+" <> content
            _ -> ""
          end
        end)
        |> Enum.join("\n")

      _ ->
        ""
    end
  end

  # Check done: tree hash match, no error verdicts, then run hkit verify
  defp check_done(acs, h1, h2, w, verifier, opts) do
    cond do
      h1 != h2 ->
        {:error, :tree_hash_mismatch}

      Enum.any?(acs, &(&1.verdict == :error)) ->
        {:error, :ac_errors}

      true ->
        all_pass = Enum.all?(acs, &(&1.verdict == :pass))
        hkit_opts = Keyword.get(opts, :hkit_opts, [])
        hkit_opts = Keyword.put(hkit_opts, :hkit_bin, Keyword.get(opts, :hkit_bin, "hkit"))

        case Workshop.Harness.Hkit.run(w, hkit_opts, %{}) do
          {:ok,
           %{
             verdict: "PASS",
             receipt_hash: rh,
             working_tree_hash: wth,
             git_sha: gs,
             tests_run: tr
           }}
          when tr > 0 ->
            gs2 = get_git_sha(w)

            if gs == gs2 do
              done = %{
                verdict: if(all_pass, do: :pass, else: :fail),
                receipt_hash: rh,
                working_tree_hash: wth,
                tree_hash: h2,
                git_sha: gs
              }

              append_event(verifier, "verify.done", done)
              {:ok, done}
            else
              {:error, :hkit_fail, "hkit git_sha mismatch"}
            end

          {:ok, %{verdict: "FAIL", receipt_hash: rh, git_sha: gs}} ->
            done = %{
              verdict: :fail,
              receipt_hash: rh,
              working_tree_hash: "",
              tree_hash: h2,
              git_sha: gs
            }

            append_event(verifier, "verify.done", done)
            {:error, :hkit_fail, "hkit verify FAIL"}

          {:error, e} ->
            {:error, :hkit_fail, inspect(e)}
        end
    end
  end

  defp get_git_sha(w) do
    case System.cmd("git", ["rev-parse", "HEAD"], cd: w, stderr_to_stdout: true) do
      {s, 0} -> String.trim(s)
      _ -> ""
    end
  end

  defp append_event(verifier, type, payload) do
    stream_id = "task:" <> Map.get(payload, :ac_id, "verify")

    case Workshop.State.EventLog.append(stream_id, 0, type, payload, %{actor: verifier}) do
      {:ok, _} -> :ok
      {:error, _} -> :ok
    end
  end
end
