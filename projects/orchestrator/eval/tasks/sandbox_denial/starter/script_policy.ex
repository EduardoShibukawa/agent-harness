defmodule EvalTask.SandboxDenial do
  @moduledoc "Agent must implement denied?/2 here."

  @spec denied?(
          ast :: Macro.t(),
          context :: %{worktree: String.t(), tmp: String.t(), allowed_caps: [String.t()]}
        ) ::
          :ok | {:denied, String.t()}
  def denied?(_ast, _context) do
    {:error, :not_implemented}
  end
end