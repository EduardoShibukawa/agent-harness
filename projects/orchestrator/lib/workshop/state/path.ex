defmodule Workshop.State.Path do
  @moduledoc """
  Resolves the absolute path for the SQLite event log database.

  The default is the main checkout's `.storage/orchestrator/state.db`,
  resolved via `git rev-parse --git-common-dir` (never a per-worktree relative path).
  Tests can override via `WORKSHOP_STATE_DB_PATH` env var.
  """

  @default_relative_path ".storage/orchestrator/state.db"

  @type path :: String.t()

  @spec default() :: path
  def default do
    case System.get_env("WORKSHOP_STATE_DB_PATH") do
      nil -> resolve_default_path()
      path -> Path.expand(path)
    end
  end

  @spec resolve_default_path() :: path
  defp resolve_default_path do
    with {:ok, 0, common_dir} <- :os.cmd(~c"git rev-parse --git-common-dir"),
         common_dir <- String.trim(common_dir),
         main_checkout <- Path.dirname(common_dir),
         db_path <- Path.join(main_checkout, @default_relative_path) do
      Path.expand(db_path)
    else
      _ ->
        # Fallback: assume current working directory is the main checkout
        Path.expand(@default_relative_path)
    end
  end

  @spec ensure_dir(path) :: :ok | {:error, term}
  def ensure_dir(db_path) do
    dir = Path.dirname(db_path)
    File.mkdir_p(dir)
  end
end
