defmodule Workshop.Harness.Hkit do
  @moduledoc """
  Runs the `hkit` CLI via MuonTrap with process-group kill on timeout.

  The fixed capability `harness.verify` v1 executes:
    `hkit verify --format json --diff --ratchet --layer all --repo <worktree>`

  Real hkit contract:
    - stdout PASS: {"receipt_hash":"blake3:<12hex>","verdict":"PASS"}
    - stdout FAIL: {"verdict":"FAIL","receipt_hash":"blake3:<12hex>","log":".storage/receipts/last-fail.log","essential":"...","hint":...,"code":"..."}
    - .storage/receipts/latest.json contains full receipt with keys:
      receipt_id, git_sha, working_tree_hash ("blake3:<64hex>"), receipt_hash ("blake3:<64hex>"),
      verdict, tests_run, tests_passed, tests_failed, stacks_checked, layers_checked,
      ratchet_status, timestamp_utc, epoch_secs, command, summary, features_profile

  Validation (PASS only):
    - receipt.verdict == stdout verdict
    - receipt.receipt_hash starts with stdout receipt_hash
    - receipt.git_sha == `git rev-parse HEAD` in worktree
    - receipt.epoch_secs >= run start time (stale receipt rejection)
    - tests_run > 0 when verdict == "PASS" (fail-closed: 0 tests executed = HARNESS_FAILED)

  Returns: %{verdict, receipt_hash, working_tree_hash, git_sha, tests_run, log, summary}
  """

  @default_timeout_ms 120_000
  @default_hkit_bin "hkit"
  @verify_argv ["verify", "--format", "json", "--diff", "--ratchet", "--layer", "all", "--repo"]

  @type result :: %{
          verdict: String.t(),
          receipt_hash: String.t(),
          working_tree_hash: String.t(),
          git_sha: String.t(),
          tests_run: non_neg_integer(),
          log: String.t() | nil,
          summary: String.t() | nil
        }

  @type run_result ::
          {:ok, result()}
          | {:error, :timeout}
          | {:error, {:non_zero_exit, non_neg_integer(), String.t()}}
          | {:error, {:invalid_json, String.t()}}
          | {:error, {:missing_receipt, String.t()}}
          | {:error, {:stale_receipt, String.t()}}
          | {:error, {:zero_tests_executed, String.t()}}

  @spec run(
          String.t(),
          keyword(),
          map()
        ) :: run_result()
  def run(worktree, opts \\ [], ctx \\ %{}) do
    hkit_bin = Keyword.get(opts, :hkit_bin, @default_hkit_bin)
    timeout_ms = Keyword.get(opts, :timeout_ms, @default_timeout_ms)
    traceparent = Map.get(ctx, "traceparent") || System.get_env("TRACEPARENT")
    tracestate = Map.get(ctx, "tracestate") || System.get_env("TRACESTATE")
    run_start_time = DateTime.utc_now() |> DateTime.to_unix()
    argv = Keyword.get(opts, :argv, @verify_argv ++ [worktree])

    with {:ok, env} <- build_env(traceparent, tracestate),
         {:ok, {stdout, exit_code}} <- run_muontrap(hkit_bin, argv, env, timeout_ms) do
      case parse_stdout(stdout) do
        {:ok, parsed} ->
          # Check if this is a FAIL verdict (non-zero exit but valid JSON with verdict FAIL)
          if exit_code != 0 and parsed.verdict == "FAIL" do
            # FAIL: parse receipt_hash, log, essential from stdout; get git_sha from worktree
            case System.cmd("git", ["rev-parse", "HEAD"], cd: worktree, stderr_to_stdout: true) do
              {git_sha, 0} ->
                git_sha = String.trim(git_sha)

                {:ok,
                 %{
                   verdict: "FAIL",
                   receipt_hash: parsed.receipt_hash || "",
                   working_tree_hash: "",
                   git_sha: git_sha,
                   tests_run: 0,
                   log: parsed.log,
                   summary: parsed.summary
                 }}

              _ ->
                {:ok,
                 %{
                   verdict: "FAIL",
                   receipt_hash: parsed.receipt_hash || "",
                   working_tree_hash: "",
                   git_sha: "",
                   tests_run: 0,
                   log: parsed.log,
                   summary: parsed.summary
                 }}
            end
          else
            # PASS verdict - need to load and validate receipt
            with {:ok, receipt} <- load_latest_receipt(worktree),
                 :ok <- validate_receipt(parsed, receipt, worktree, run_start_time) do
              {:ok, build_result(parsed, receipt)}
            else
              {:error, reason} -> {:error, reason}
            end
          end

        {:error, {:invalid_json, reason}} ->
          # If exit code is non-zero and we can't parse JSON, it's a HARNESS_FAILED
          if exit_code != 0 do
            {:error, {:non_zero_exit, exit_code, stdout}}
          else
            {:error, {:invalid_json, "stdout JSON decode failed: #{reason}"}}
          end
      end
    else
      {:error, reason} -> {:error, reason}
    end
  end

  @spec build_env(String.t() | nil, String.t() | nil) :: {:ok, [{String.t(), String.t()}]}
  defp build_env(traceparent, tracestate) do
    # ALLOWLIST only - only these vars are passed to the child process.
    # We use `env -i` in run_muontrap to start with a clean environment.
    # HKIT_OUTPUT removed - using --format json flag instead to avoid leaking into cargo test
    allowed_vars = [
      "PATH",
      "HOME",
      "USER",
      "LANG",
      "LC_ALL",
      "TMPDIR",
      "TERM"
    ]

    base_env =
      Enum.reduce(allowed_vars, [], fn var, acc ->
        case System.get_env(var) do
          nil -> acc
          value -> [{var, value} | acc]
        end
      end)

    trace_env =
      Enum.filter(
        [
          {"TRACEPARENT", traceparent},
          {"TRACESTATE", tracestate}
        ],
        fn {_, v} -> v != nil end
      )

    {:ok, base_env ++ trace_env}
  end

  @spec run_muontrap(
          String.t(),
          [String.t()],
          [{String.t(), String.t()}],
          non_neg_integer()
        ) ::
          {:ok, {String.t(), non_neg_integer() | :timeout}}
          | {:error, :timeout}
          | {:error, {:non_zero_exit, non_neg_integer(), String.t()}}
  defp run_muontrap(bin, argv, env, timeout_ms) do
    # Use `env -i` to start with a clean environment, then set only allowed vars
    # This ensures no parent env vars leak through
    env_args = Enum.flat_map(env, fn {k, v} -> [k <> "=" <> v] end)
    full_argv = ["env", "-i" | env_args] ++ [bin | argv]

    case MuonTrap.cmd("env", full_argv, timeout: timeout_ms, stderr_to_stdout: true) do
      {out, 0} ->
        {:ok, {out, 0}}

      {_out, :timeout} ->
        {:error, :timeout}

      {out, code} when is_integer(code) ->
        {:ok, {out, code}}

      {out, reason} ->
        {:error, {:non_zero_exit, -1, inspect(reason) <> "\n" <> out}}
    end
  end

  @spec parse_stdout(String.t()) ::
          {:ok,
           %{
             verdict: String.t(),
             receipt_hash: String.t() | nil,
             log: String.t() | nil,
             summary: String.t() | nil
           }}
          | {:error, {:invalid_json, String.t()}}
  defp parse_stdout(stdout) do
    case JSON.decode(stdout) do
      {:ok,
       %{
         "verdict" => verdict,
         "receipt_hash" => receipt_hash,
         "log" => log,
         "essential" => essential
       }}
      when is_binary(verdict) and is_binary(receipt_hash) and is_binary(log) and
             is_binary(essential) ->
        # FAIL verdict with receipt_hash, log, and essential
        summary = String.slice(essential, 0, 500)
        {:ok, %{verdict: verdict, receipt_hash: receipt_hash, log: log, summary: summary}}

      {:ok, %{"verdict" => verdict, "receipt_hash" => receipt_hash}}
      when is_binary(verdict) and is_binary(receipt_hash) ->
        {:ok, %{verdict: verdict, receipt_hash: receipt_hash, log: nil, summary: nil}}

      {:ok, %{"verdict" => verdict}} when is_binary(verdict) ->
        # FAIL verdict without receipt_hash (e.g., missing manifest)
        {:ok, %{verdict: verdict, receipt_hash: nil, log: nil, summary: nil}}

      {:ok, _} ->
        {:error, {:invalid_json, "stdout missing 'verdict'"}}

      {:error, reason} ->
        {:error, {:invalid_json, "stdout JSON decode failed: #{inspect(reason)}"}}
    end
  end

  @spec load_latest_receipt(String.t()) ::
          {:ok, map()} | {:error, {:missing_receipt, String.t()}}
  defp load_latest_receipt(worktree) do
    receipt_path = Path.join([worktree, ".storage", "receipts", "latest.json"])

    case File.read(receipt_path) do
      {:ok, content} ->
        case JSON.decode(content) do
          {:ok, receipt} ->
            {:ok, receipt}

          {:error, reason} ->
            {:error, {:missing_receipt, "latest.json JSON decode failed: #{inspect(reason)}"}}
        end

      {:error, reason} ->
        {:error, {:missing_receipt, "latest.json not found: #{inspect(reason)}"}}
    end
  end

  @spec validate_receipt(map(), map(), String.t(), non_neg_integer()) ::
          :ok
          | {:error, {:stale_receipt, String.t()}}
          | {:error, {:zero_tests_executed, String.t()}}
  defp validate_receipt(parsed, receipt, worktree, run_start_time) do
    # 1. receipt.verdict == stdout verdict
    if receipt["verdict"] != parsed.verdict do
      {:error,
       {:stale_receipt,
        "receipt verdict #{receipt["verdict"]} != stdout verdict #{parsed.verdict}"}}
    else
      # 2. receipt.receipt_hash starts with stdout receipt_hash (short form)
      short_hash = parsed.receipt_hash
      full_hash = receipt["receipt_hash"]

      if not String.starts_with?(full_hash, short_hash) do
        {:error,
         {:stale_receipt, "receipt receipt_hash #{full_hash} doesn't match stdout #{short_hash}"}}
      else
        # 3. receipt.git_sha == git rev-parse HEAD
        case System.cmd("git", ["rev-parse", "HEAD"], cd: worktree, stderr_to_stdout: true) do
          {current_sha, 0} ->
            current_sha = String.trim(current_sha)

            if receipt["git_sha"] != current_sha do
              {:error,
               {:stale_receipt,
                "receipt git_sha #{receipt["git_sha"]} != current HEAD #{current_sha}"}}
            else
              # 4. receipt.epoch_secs >= run start time (stale receipt from earlier run)
              epoch_secs = receipt["epoch_secs"]

              if is_nil(epoch_secs) or epoch_secs < run_start_time do
                {:error,
                 {:stale_receipt,
                  "receipt epoch_secs #{epoch_secs} < run start #{run_start_time}"}}
              else
                # 5. tests_run > 0 when verdict == "PASS" (fail-closed)
                tests_run = receipt["tests_run"] || 0

                if parsed.verdict == "PASS" and tests_run == 0 do
                  {:error, {:zero_tests_executed, "0 tests executed with PASS verdict"}}
                else
                  :ok
                end
              end
            end

          {output, code} ->
            {:error, {:stale_receipt, "git rev-parse failed: #{code} #{output}"}}
        end
      end
    end
  end

  @spec build_result(map(), map()) :: result()
  defp build_result(parsed, receipt) do
    %{
      verdict: parsed.verdict,
      receipt_hash: receipt["receipt_hash"],
      working_tree_hash: receipt["working_tree_hash"],
      git_sha: receipt["git_sha"],
      tests_run: receipt["tests_run"] || 0,
      log: nil,
      summary: nil
    }
  end
end
