defmodule Workshop.Memory do
  @moduledoc "OKF memory facade (session/project/user scopes)."
  alias Workshop.Memory.{Bundle, Storage}

  @scopes [:session, :project, :user]

  @spec scopes() :: [atom()]
  def scopes, do: @scopes

  @spec store(atom(), String.t(), map(), module()) :: :ok | {:error, term()}
  def store(scope, id, attrs, backend \\ Storage.FileBackend) when scope in @scopes do
    content = Bundle.render(attrs)
    backend.write(scope, id, content)
  end

  @spec load(atom(), String.t(), module()) :: {:ok, map()} | {:error, term()}
  def load(scope, id, backend \\ Storage.FileBackend) when scope in @scopes do
    with {:ok, text} <- backend.read(scope, id) do
      Bundle.parse(text)
    end
  end

  @spec list(atom(), module()) :: {:ok, [String.t()]} | {:error, term()}
  def list(scope, backend \\ Storage.FileBackend) when scope in @scopes do
    backend.list(scope)
  end
end

EOF
