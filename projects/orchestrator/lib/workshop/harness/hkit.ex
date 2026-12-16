defmodule Workshop.Harness.Hkit do
  @moduledoc """
  Runs the `hkit` CLI via MuonTrap with process-group kill on timeout.

  The fixed capability `harness.verify` v1 executes:
    `hkit verify --diff --ratchet --layer all --repo <worktree>`

  Returns a structured result with verdict, receipt, and tree_hash.
  The receipt is rejected (HARNESS_FAILED) if its tree_hash differs from the
  worktree's current tree (stale receipt).
  """

  @default_timeout_ms 120_000
  @default_hkit_bin "hkit"
  @verify_argv ["verify", "--diff", "--ratchet", "--layer", "all", "--repo"]

  @type result :: %{
          verdict: String.t(),
          receipt: map(),
          tree_hash: String.t()
        }

  @type run_result ::
          {:ok, result()}
          | {:error, :timeout}
          | {:error, {:non_zero_exit, non_neg_integer(), String.t()}}
          | {:error, {:invalid_json, String.t()}}
          | {:error, {:missing_receipt, String.t()}}
          | {:error, {:stale_receipt, String.t()}}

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

    with {:ok, argv} <- build_verify_argv(worktree),
         {:ok, env} <- build_env(traceparent, tracestate),
         {:ok, output} <- run_muontrap(hkit_bin, argv, env, timeout_ms, worktree),
         {:ok, parsed} <- parse_output(output),
         {:ok, receipt} <- load_receipt(parsed, worktree),
         {:ok, tree_hash} <- current_tree_hash(worktree),
         :ok <- verify_receipt_fresh(receipt, tree_hash) do
      {:ok, %{verdict: parsed["verdict"], receipt: receipt, tree_hash: tree_hash}}
    else
      {:error, reason} -> {:error, reason}
    end
  end

  @spec build_verify_argv(String.t()) :: {:ok, [String.t()]} | {:error, term}
  defp build_verify_argv(worktree) do
    case Path.expand(worktree) do
      expanded when is_binary(expanded) and expanded != "" ->
        {:ok, @verify_argv ++ [expanded]}

      _ ->
        {:error, :invalid_worktree}
    end
  end

  @spec build_env(String.t() | nil, String.t() | nil) :: {:ok, [{String.t(), String.t()}]}
  defp build_env(traceparent, tracestate) do
    base_env =
      System.get_env()
      |> Enum.reject(fn {k, _} ->
        # Scrub secrets and noisy vars; keep only what's needed
        String.match?(k, ~r/^(?:SECRET|TOKEN|KEY|PASS|AUTH|CRED)/i) or
          k in ["HTTP_PROXY", "HTTPS_PROXY", "NO_PROXY"]
      end)
      |> Enum.map(fn {k, v} -> {k, to_string(v)} end)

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
          non_neg_integer(),
          String.t()
        ) ::
          {:ok, String.t()}
          | {:error, :timeout}
          | {:error, {:non_zero_exit, non_neg_integer(), String.t()}}
  defp run_muontrap(bin, argv, env, timeout_ms, worktree) do
    case MuonTrap.cmd(bin, argv, timeout: timeout_ms, cd: worktree, env: env) do
      {out, 0} ->
        {:ok, out}

      {_out, :timeout} ->
        {:error, :timeout}

      {out, code} when is_integer(code) ->
        {:error, {:non_zero_exit, code, out}}

      {out, reason} ->
        {:error, {:non_zero_exit, -1, inspect(reason) <> "\n" <> out}}
    end
  end

  @spec parse_output(String.t()) :: {:ok, map()} | {:error, {:invalid_json, String.t()}}
  defp parse_output(output) do
    case JSON.decode(output) do
      {:ok, %{"verdict" => verdict} = parsed} when is_binary(verdict) ->
        {:ok, parsed}

      {:ok, _} ->
        {:error, {:invalid_json, "missing or invalid 'verdict' field"}}

      {:error, reason} ->
        {:error, {:invalid_json, "JSON decode failed: #{inspect(reason)}"}}
    end
  end

  @spec load_receipt(map(), String.t()) :: {:ok, map()} | {:error, {:missing_receipt, String.t()}}
  defp load_receipt(parsed, worktree) do
    receipt_path = Map.get(parsed, "receipt_path")

    case receipt_path do
      nil ->
        {:error, {:missing_receipt, "hkit output missing receipt_path"}}

      path ->
        abs_path = Path.expand(path)
        # If path is relative (doesn't start with /), resolve from worktree
        final_path =
          if String.starts_with?(path, "/"), do: abs_path, else: Path.join([worktree, path])

        case File.read(final_path) do
          {:ok, content} ->
            case JSON.decode(content) do
              {:ok, receipt} ->
                {:ok, receipt}

              {:error, reason} ->
                {:error, {:missing_receipt, "receipt JSON decode failed: #{inspect(reason)}"}}
            end

          {:error, reason} ->
            {:error, {:missing_receipt, "receipt file not found: #{inspect(reason)}"}}
        end
    end
  end

  @spec current_tree_hash(String.t()) :: {:ok, String.t()} | {:error, term}
  defp current_tree_hash(worktree) do
    case System.cmd("git", ["rev-parse", "HEAD"], cd: worktree, stderr_to_stdout: true) do
      {hash, 0} -> {:ok, String.trim(hash)}
      {output, code} -> {:error, {:git_failed, code, output}}
    end
  end

  @spec verify_receipt_fresh(map(), String.t()) :: :ok | {:error, {:stale_receipt, String.t()}}
  defp verify_receipt_fresh(receipt, current_tree_hash) do
    receipt_tree_hash = Map.get(receipt, "tree_hash")

    case receipt_tree_hash do
      nil ->
        {:error, {:stale_receipt, "receipt missing tree_hash"}}

      rh when rh == current_tree_hash ->
        :ok

      _ ->
        {:error,
         {:stale_receipt,
          "receipt tree_hash #{receipt_tree_hash} != current #{current_tree_hash}"}}
    end
  end
end
