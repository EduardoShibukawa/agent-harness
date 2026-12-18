defmodule Workshop.Channel.Registry do
  @moduledoc """
  Closed job registry for the execution broker (SPEC-H67 F1 / AC-1).

  Pure module: no I/O, no processes. `validate/1` accepts a request map with string
  keys and returns the normalised job, or `{:error, :CHANNEL_JOB_DENIED, reason}`.
  Unknown kinds, unknown top-level keys, forbidden command fields (`cmd`, `argv`,
  `command`, `env`, `shell`), malformed `task_id`/`commit`, and roles outside the
  job's `allowed_roles` are all denied. Atoms are created only from the fixed
  registry below, never from request input.
  """

  @error_codes ["CHANNEL_JOB_DENIED"]

  @allowed_top_level_keys ["kind", "task_id", "commit", "role", "idempotency_key"]
  @required_keys ["kind", "task_id", "commit", "role"]
  @forbidden_keys ["cmd", "argv", "command", "env", "shell"]

  @task_id_pattern ~r/\A[A-Za-z0-9._-]{1,64}\z/
  @commit_pattern ~r/\A[0-9a-f]{7,40}\z/

  @roles %{
    "coordinator" => :coordinator,
    "implementer" => :implementer,
    "verifier" => :verifier
  }

  @kinds %{
    "sandbox.denial_suite" => %{
      v: 1,
      scope: :exec,
      args_schema: %{"commit" => :string},
      timeout_ms: 120_000,
      allowed_roles: [:coordinator, :implementer, :verifier]
    }
  }

  @type job :: %{
          v: non_neg_integer(),
          scope: :exec,
          args_schema: map(),
          timeout_ms: non_neg_integer(),
          allowed_roles: [atom()]
        }
  @type request :: %{
          kind: String.t(),
          v: non_neg_integer(),
          task_id: String.t(),
          commit: String.t(),
          role: atom(),
          idempotency_key: String.t() | nil,
          job: job()
        }

  @spec kinds() :: %{String.t() => job()}
  def kinds, do: @kinds

  @spec error_codes() :: [String.t()]
  def error_codes, do: @error_codes

  @spec authorize(String.t(), atom() | String.t()) :: :ok | {:error, :CHANNEL_JOB_DENIED}
  def authorize(kind, role) do
    with {:ok, job} <- fetch_job(kind),
         {:ok, role_atom} <- fetch_role(role),
         true <- role_atom in job.allowed_roles do
      :ok
    else
      _ -> {:error, :CHANNEL_JOB_DENIED}
    end
  end

  @spec validate(term()) :: {:ok, request()} | {:error, :CHANNEL_JOB_DENIED, String.t()}
  def validate(request) when is_map(request) do
    with :ok <- check_no_forbidden_keys(request),
         :ok <- check_top_level_keys(request),
         :ok <- check_required_keys(request),
         {:ok, job} <- fetch_job(request["kind"]),
         :ok <- check_task_id(request["task_id"]),
         :ok <- check_commit(request["commit"]),
         {:ok, role} <- fetch_role(request["role"]),
         :ok <- check_role_allowed(role, job),
         :ok <- check_idempotency_key(request["idempotency_key"]) do
      {:ok, normalise(request, job, role)}
    else
      {:error, reason} -> {:error, :CHANNEL_JOB_DENIED, reason}
    end
  end

  def validate(_request), do: {:error, :CHANNEL_JOB_DENIED, "request must be a map"}

  defp normalise(request, job, role) do
    %{
      kind: request["kind"],
      v: job.v,
      task_id: request["task_id"],
      commit: request["commit"],
      role: role,
      idempotency_key: Map.get(request, "idempotency_key"),
      job: job
    }
  end

  defp check_no_forbidden_keys(value) do
    if key = find_forbidden_key(value),
      do: {:error, "forbidden key #{inspect(key)}"},
      else: :ok
  end

  defp find_forbidden_key(map) when is_map(map) do
    Enum.find_value(map, fn {key, value} ->
      if key in @forbidden_keys, do: key, else: find_forbidden_key(value)
    end)
  end

  defp find_forbidden_key(list) when is_list(list) do
    Enum.find_value(list, &find_forbidden_key/1)
  end

  defp find_forbidden_key(_value), do: nil

  defp check_top_level_keys(request) do
    case Map.keys(request) -- @allowed_top_level_keys do
      [] -> :ok
      [key | _rest] -> {:error, "unknown top-level key #{inspect(key)}"}
    end
  end

  defp check_required_keys(request) do
    case Enum.reject(@required_keys, &Map.has_key?(request, &1)) do
      [] -> :ok
      [key | _rest] -> {:error, "missing required key #{inspect(key)}"}
    end
  end

  defp fetch_job(kind) when is_binary(kind) do
    case Map.fetch(@kinds, kind) do
      {:ok, job} -> {:ok, job}
      :error -> {:error, "unknown job kind #{inspect(kind)}"}
    end
  end

  defp fetch_job(other), do: {:error, "job kind must be a string, got #{inspect(other)}"}

  defp fetch_role(role) when is_binary(role) do
    case Map.fetch(@roles, role) do
      {:ok, role_atom} -> {:ok, role_atom}
      :error -> {:error, "unknown role #{inspect(role)}"}
    end
  end

  defp fetch_role(role) when is_atom(role) do
    if role in Map.values(@roles),
      do: {:ok, role},
      else: {:error, "unknown role #{inspect(role)}"}
  end

  defp fetch_role(other), do: {:error, "role must be a string, got #{inspect(other)}"}

  defp check_role_allowed(role, job) do
    if role in job.allowed_roles,
      do: :ok,
      else: {:error, "role #{inspect(role)} is not allowed for this job kind"}
  end

  defp check_task_id(task_id) when is_binary(task_id) do
    if Regex.match?(@task_id_pattern, task_id),
      do: :ok,
      else: {:error, "task_id must match ^[A-Za-z0-9._-]{1,64}$"}
  end

  defp check_task_id(other), do: {:error, "task_id must be a string, got #{inspect(other)}"}

  defp check_commit(commit) when is_binary(commit) do
    if Regex.match?(@commit_pattern, commit),
      do: :ok,
      else: {:error, "commit must be 7-40 lowercase hex characters"}
  end

  defp check_commit(other), do: {:error, "commit must be a string, got #{inspect(other)}"}

  defp check_idempotency_key(nil), do: :ok

  defp check_idempotency_key(key) when is_binary(key), do: :ok

  defp check_idempotency_key(other),
    do: {:error, "idempotency_key must be a string, got #{inspect(other)}"}
end
