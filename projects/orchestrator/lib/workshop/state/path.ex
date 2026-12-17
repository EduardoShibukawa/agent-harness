defmodule Workshop.State.Path do
  @moduledoc """
  Resolves the absolute path for the SQLite event log database.

  The default is the main checkout's `.storage/orchestrator/state.db`,
  resolved via `git rev-parse --path-format=absolute --git-common-dir`
  (never a per-worktree relative path).
  Configurable via `Application.get_env(:workshop, :state_db_path)`
  or `WORKSHOP_STATE_DB_PATH` env var.
  """

  @default_relative_path ".storage/orchestrator/state.db"

  @type path :: String.t()

  @spec default() :: path
  def default, do: default(File.cwd!())

  @spec default(String.t()) :: path
  def default(cwd) do
    case config_path() do
      nil -> resolve_default_path(cwd)
      path -> Path.expand(path)
    end
  end

  @spec config_path() :: path | nil
  defp config_path do
    with nil <- System.get_env("WORKSHOP_STATE_DB_PATH"),
         {:ok, path} <- Application.fetch_env(:workshop, :state_db_path) do
      path
    else
      _ -> System.get_env("WORKSHOP_STATE_DB_PATH")
    end
  end

  @spec resolve_default_path(String.t()) :: path
  defp resolve_default_path(cwd) do
    cmd = ["rev-parse", "--path-format=absolute", "--git-common-dir"]

    case System.cmd("git", cmd, cd: cwd, stderr_to_stdout: true) do
      {common_dir, 0} ->
        common_dir = String.trim(common_dir)
        main_checkout = Path.dirname(common_dir)
        db_path = Path.join(main_checkout, @default_relative_path)
        Path.expand(db_path)

      {_output, _code} ->
        msg =
          "Not inside a git repository and no state_db_path configured. " <>
            "Set Application.put_env(:workshop, :state_db_path, '/absolute/path/to/state.db') " <>
            "or WORKSHOP_STATE_DB_PATH."

        raise msg
    end
  end

  @spec ensure_dir(path) :: :ok | {:error, term}
  def ensure_dir(db_path) do
    dir = Path.dirname(db_path)
    File.mkdir_p(dir)
  end

  @spec data_ml_dir() :: String.t()
  def data_ml_dir do
    data_ml_dir(File.cwd!())
  end

  @spec data_ml_dir(String.t()) :: String.t()
  def data_ml_dir(cwd) do
    # First try to find data-ml relative to the current directory (for worktree)
    data_ml_candidate = Path.join(cwd, "../../data-ml")

    if File.exists?(data_ml_candidate) do
      Path.expand(data_ml_candidate)
    else
      # Fall back to git-common-dir rule (main checkout)
      case System.cmd("git", ["rev-parse", "--path-format=absolute", "--git-common-dir"],
             cd: cwd,
             stderr_to_stdout: true
           ) do
        {common_dir, 0} ->
          common_dir = String.trim(common_dir)
          main_checkout = Path.dirname(common_dir)
          Path.join(main_checkout, "data-ml")

        _ ->
          Path.expand(data_ml_candidate)
      end
    end
  end
end
