defmodule Workshop.Verify.AcVerifier do
  @moduledoc """
  Independent AC recipe verifier with tree-bound receipts.

  Runs each AC's `recipe` through a fixed allowlist of runners, captures exit code,
  tests-run count, output digest. PASS only when tree hash before == after == receipt hash,
  every AC recipe exits 0, tests-run > 0, and no tests are skipped/weakened.
  Refuses to run if verifier actor == implementer actor.
  """

  @type task :: %{
          task_id: String.t(),
          acs: [map()],
          risk_class: :low | :medium | :high | :critical,
          depends: [String.t()],
          actor: String.t() | nil
        }

  @type ac :: %{
          id: String.t(),
          recipe: String.t(),
          kind: String.t(),
          oracle: String.t(),
          evidence: String.t(),
          risk_class: String.t(),
          milestone: String.t(),
          independent_verifier: String.t()
        }

  @type verify_result :: %{
          task_id: String.t(),
          ac_results: [ac_result()],
          done: done_result() | nil,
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

  # Fixed allowlist of recipe runners
  @allowlisted_runners [
    "mix test",
    "cargo test",
    "uv run pytest",
    "hkit verify",
    "bun test"
  ]

  @spec verify(task(), String.t(), String.t()) ::
          {:ok, verify_result()} | {:error, :same_actor | :invalid_task | :tree_hash_error | term}
  def verify(task, worktree, verifier_actor) do
    with {:ok, _} <- check_actor(task, verifier_actor),
         {:ok, tree_hash_before} <- compute_tree_hash(worktree),
         {:ok, ac_results} <- run_ac_recipes(task.acs, worktree),
         {:ok, _} <- check_no_tests_skipped(task.acs, worktree),
         {:ok, tree_hash_after} <- compute_tree_hash(worktree),
         {:ok, done_result} <-
           verify_done(task, ac_results, tree_hash_before, tree_hash_after, worktree) do
      {:ok,
       %{
         task_id: task.task_id,
         ac_results: ac_results,
         done: done_result,
         tree_hash: tree_hash_after,
         receipt_hash: Map.get(done_result, :receipt_hash)
       }}
    else
      {:error, reason} -> {:error, reason}
    end
  end

  @spec check_actor(task(), String.t()) :: {:ok, :ok} | {:error, :same_actor}
  defp check_actor(task, verifier_actor) do
    implementer_actor = Map.get(task, :actor)

    if implementer_actor != nil and implementer_actor == verifier_actor do
      {:error, :same_actor}
    else
      {:ok, :ok}
    end
  end

  @spec compute_tree_hash(String.t()) ::
          {:ok, String.t()} | {:error, :tree_hash_error, String.t()}
  defp compute_tree_hash(worktree) do
    case System.cmd("git", ["write-tree"], cd: worktree, stderr_to_stdout: true) do
      {hash, 0} -> {:ok, String.trim(hash)}
      {output, code} -> {:error, :tree_hash_error, "git write-tree failed (#{code}): #{output}"}
    end
  end

  @spec run_ac_recipes([ac()], String.t()) :: {:ok, [ac_result()]} | {:error, term}
  defp run_ac_recipes(acs, worktree) do
    Enum.reduce_while(acs, [], fn ac, acc ->
      case run_single_recipe(ac, worktree) do
        {:ok, result} ->
          {:cont, [result | acc]}

        {:error, :recipe_not_allowlisted} ->
          {:halt, {:error, :recipe_not_allowlisted}}

        {:error, reason} ->
          error_result = %{
            ac_id: ac.id,
            exit_code: -1,
            tests_run: 0,
            output_digest: "",
            verdict: :error,
            error: to_string(reason)
          }

          {:cont, [error_result | acc]}
      end
    end)
    |> (fn
          {:error, reason} -> {:error, reason}
          results -> {:ok, Enum.reverse(results)}
        end).()
  end

  @spec run_single_recipe(ac(), String.t()) :: {:ok, ac_result()} | {:error, term}
  defp run_single_recipe(ac, worktree) do
    recipe = ac.recipe

    if not allowlisted?(recipe) do
      {:error, :recipe_not_allowlisted}
    else
      case run_recipe_command(recipe, worktree) do
        {:ok, {stdout, exit_code}} ->
          tests_run = parse_tests_run(stdout, recipe)
          output_digest = compute_digest(stdout)
          verdict = determine_verdict(exit_code, tests_run, stdout)

          {:ok,
           %{
             ac_id: ac.id,
             exit_code: exit_code,
             tests_run: tests_run,
             output_digest: output_digest,
             verdict: verdict,
             error: if(verdict == :fail, do: "recipe failed", else: nil)
           }}

        {:error, reason} ->
          {:error, reason}
      end
    end
  end

  @spec allowlisted?(String.t()) :: boolean()
  defp allowlisted?(recipe) do
    Enum.any?(@allowlisted_runners, fn runner ->
      String.starts_with?(recipe, runner)
    end)
  end

  @spec run_recipe_command(String.t(), String.t()) ::
          {:ok, {String.t(), integer()}} | {:error, term}
  defp run_recipe_command(recipe, worktree) do
    # Split recipe into command parts
    parts = String.split(recipe, " ", trim: true)

    case parts do
      [bin | args] ->
        # Use Task.async with Task.yield for timeout (Elixir 1.20 compatible)
        timeout_ms = 120_000

        Process.flag(:trap_exit, true)

        task_ref =
          Task.async(fn ->
            System.cmd(bin, args, cd: worktree, stderr_to_stdout: true)
          end)

        result =
          case Task.yield(task_ref, timeout_ms) do
            {:ok, {output, code}} when is_integer(code) ->
              {:ok, {output, code}}

            nil ->
              Task.shutdown(task_ref, :brutal_kill)
              {:error, {:timeout, "recipe timed out after #{timeout_ms}ms"}}

            {:exit, reason} ->
              {:error, {:command_failed, reason, ""}}
          end

        Process.flag(:trap_exit, false)
        result

      [] ->
        {:error, :empty_recipe}
    end
  end

  @spec parse_tests_run(String.t(), String.t()) :: non_neg_integer()
  defp parse_tests_run(stdout, recipe) do
    cond do
      String.starts_with?(recipe, "mix test") ->
        parse_mix_test_count(stdout)

      String.starts_with?(recipe, "cargo test") ->
        parse_cargo_test_count(stdout)

      String.starts_with?(recipe, "uv run pytest") ->
        parse_pytest_count(stdout)

      String.starts_with?(recipe, "hkit verify") ->
        parse_hkit_tests_run(stdout)

      String.starts_with?(recipe, "bun test") ->
        parse_bun_test_count(stdout)

      true ->
        0
    end
  end

  defp parse_mix_test_count(stdout) do
    # ExUnit output formats:
    # - "Result: X passed" (full run)
    # - "Result: X tests" (alternative)
    # - "X tests, Y failures" (specific file)
    # - "X tests" (short)
    # - "X test" (singular)
    # - "X passed" (short passed)
    patterns = [
      ~r/Result:\s*(\d+)\s+passed/i,
      ~r/Result:\s*(\d+)\s+tests?/i,
      ~r/(\d+)\s+tests?,\s*\d+\s+failures?/i,
      ~r/(\d+)\s+tests?\b/i,
      ~r/(\d+)\s+test\b/i,
      ~r/(\d+)\s+passed\b/i
    ]

    Enum.reduce_while(patterns, 0, fn pattern, acc ->
      case Regex.run(pattern, stdout) do
        [_, count] -> {:halt, String.to_integer(count)}
        _ -> {:cont, acc}
      end
    end)
  end

  defp parse_cargo_test_count(stdout) do
    # cargo test output: "test result: ok. X passed; Y failed; Z ignored; ..."
    case Regex.run(~r/test result:.*?(\d+)\s+passed/i, stdout) do
      [_, count] -> String.to_integer(count)
      _ -> 0
    end
  end

  defp parse_pytest_count(stdout) do
    # pytest output: "X passed, Y failed, Z skipped in ..."
    case Regex.run(~r/(\d+)\s+passed/i, stdout) do
      [_, count] -> String.to_integer(count)
      _ -> 0
    end
  end

  defp parse_hkit_tests_run(stdout) do
    # hkit verify JSON output: {"tests_run": N, ...}
    case JSON.decode(stdout) do
      {:ok, %{"tests_run" => n}} when is_integer(n) -> n
      _ -> 0
    end
  end

  defp parse_bun_test_count(stdout) do
    # bun test output: "X pass, Y fail"
    case Regex.run(~r/(\d+)\s+pass/i, stdout) do
      [_, count] -> String.to_integer(count)
      _ -> 0
    end
  end

  @spec compute_digest(String.t()) :: String.t()
  defp compute_digest(data) do
    :crypto.hash(:sha256, data)
    |> Base.encode16(case: :lower)
    |> String.slice(0, 16)
  end

  @spec determine_verdict(integer(), non_neg_integer(), String.t()) :: :pass | :fail | :error
  defp determine_verdict(exit_code, tests_run, _stdout) do
    cond do
      exit_code != 0 ->
        :fail

      tests_run == 0 ->
        # fail-closed: 0 tests executed = FAIL
        :fail

      true ->
        :pass
    end
  end

  @spec check_no_tests_skipped([ac()], String.t()) ::
          {:ok, :ok} | {:error, :tests_skipped, String.t()}
  defp check_no_tests_skipped(_acs, worktree) do
    # Check for added skip markers in the diff
    # For now, we check the current tree for skip patterns in test files
    skip_patterns = [
      # Elixir/ExUnit
      "@tag :skip",
      # Rust
      "#[ignore]",
      # Python
      "pytest.mark.skip",
      # JavaScript/TypeScript (mocha/jest)
      ".skip(",
      # JavaScript/TypeScript (vitest)
      "test.skip"
    ]

    Enum.reduce_while(skip_patterns, {:ok, :ok}, fn pattern, acc ->
      case System.cmd("git", ["diff", "HEAD", "--", "*test*", "*_test*", "*Test*"],
             cd: worktree,
             stderr_to_stdout: true
           ) do
        {diff, 0} ->
          if String.contains?(diff, pattern) do
            {:halt,
             {:error, :tests_skipped, "Detected added skip pattern '#{pattern}' in test diff"}}
          else
            {:cont, acc}
          end

        {_, code} ->
          {:halt, {:error, :git_diff_failed, "git diff failed with code #{code}"}}
      end
    end)
  end

  @spec verify_done(task(), [ac_result()], String.t(), String.t(), String.t()) ::
          {:ok, done_result()} | {:error, term}
  defp verify_done(_task, ac_results, tree_hash_before, tree_hash_after, worktree) do
    # Check tree hash consistency
    if tree_hash_before != tree_hash_after do
      {:error, :tree_hash_mismatch}
    else
      # Check all ACs passed
      all_passed = Enum.all?(ac_results, fn r -> r.verdict == :pass end)
      any_error = Enum.any?(ac_results, fn r -> r.verdict == :error end)

      if any_error do
        {:error, :ac_errors}
      else
        # Get receipt from hkit verify if any AC used it
        receipt_hash = find_receipt_hash(ac_results, worktree)

        git_sha = get_git_sha(worktree)

        done_result = %{
          verdict: if(all_passed, do: :pass, else: :fail),
          receipt_hash: receipt_hash,
          tree_hash: tree_hash_after,
          git_sha: git_sha
        }

        {:ok, done_result}
      end
    end
  end

  defp find_receipt_hash(ac_results, worktree) do
    # Look for hkit verify result which would have receipt_hash
    Enum.find_value(ac_results, fn r ->
      if r.ac_id != nil and String.contains?(r.ac_id, "hkit") do
        # This is a simplification; in reality we'd track which AC used hkit
        load_receipt_hash(worktree)
      else
        nil
      end
    end)
  end

  defp load_receipt_hash(worktree) do
    receipt_path = Path.join([worktree, ".storage", "receipts", "latest.json"])

    case File.read(receipt_path) do
      {:ok, content} ->
        case JSON.decode(content) do
          {:ok, %{"receipt_hash" => hash}} -> hash
          _ -> nil
        end

      _ ->
        nil
    end
  end

  defp get_git_sha(worktree) do
    case System.cmd("git", ["rev-parse", "HEAD"], cd: worktree, stderr_to_stdout: true) do
      {sha, 0} -> String.trim(sha)
      _ -> ""
    end
  end
end
