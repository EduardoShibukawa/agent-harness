defmodule Cavaco.Session do
  @moduledoc """
  In-memory session state with append-only JSONL persistence at the edge.

  A session struct holds `id`, `cwd`, `config`, trust state, `history`
  and `usage`. There is no global or process state: everything is passed
  explicitly and every function returns a new struct.

  Persistence is edge I/O with an injectable path: `append/2` writes one
  JSON line per snapshot, and `resume/2` rebuilds the latest snapshot for
  an id from a JSONL file. Tests use temp dirs, never the real home.
  """

  defstruct id: nil,
            cwd: nil,
            config: %{},
            trusted: false,
            history: [],
            usage: %{input_tokens: 0, output_tokens: 0},
            started_at: nil

  @type t :: %__MODULE__{
          id: String.t() | nil,
          cwd: String.t() | nil,
          config: map(),
          trusted: boolean(),
          history: [map()],
          usage: %{input_tokens: non_neg_integer(), output_tokens: non_neg_integer()},
          started_at: String.t() | nil
        }

  @doc """
  Builds a new session. `:id` defaults to a random hex id; `:cwd` and
  `:started_at` may be injected for deterministic tests.
  """
  @spec new(keyword()) :: t()
  def new(opts \\ []) do
    %__MODULE__{
      id: Keyword.get(opts, :id) || generate_id(),
      cwd: Keyword.get(opts, :cwd),
      config: Keyword.get(opts, :config, %{}),
      trusted: Keyword.get(opts, :trusted, false),
      history: Keyword.get(opts, :history, []),
      usage: Keyword.get(opts, :usage, %{input_tokens: 0, output_tokens: 0}),
      started_at: Keyword.get(opts, :started_at, DateTime.utc_now() |> DateTime.to_iso8601())
    }
  end

  @doc "Appends an entry to the session history (in-memory, pure)."
  @spec record(t(), map()) :: t()
  def record(%__MODULE__{} = session, entry) when is_map(entry) do
    %{session | history: session.history ++ [entry]}
  end

  @doc "Accumulates token usage (in-memory, pure)."
  @spec add_usage(t(), non_neg_integer(), non_neg_integer()) :: t()
  def add_usage(%__MODULE__{} = session, input, output)
      when is_integer(input) and is_integer(output) do
    usage = %{
      input_tokens: session.usage.input_tokens + input,
      output_tokens: session.usage.output_tokens + output
    }

    %{session | usage: usage}
  end

  @doc """
  Appends the session as one JSON line to `path`, creating parent
  directories. Append-only: existing records are never rewritten.
  """
  @spec append(t(), String.t()) :: :ok | {:error, term()}
  def append(%__MODULE__{} = session, path) do
    line = session |> to_record() |> JSON.encode!()

    with :ok <- File.mkdir_p(Path.dirname(path)) do
      File.write(path, line <> "\n", [:append])
    end
  end

  @doc """
  Reads a JSONL file into a list of maps. A missing file yields `{:ok, []}`.
  """
  @spec read(String.t()) :: {:ok, [map()]} | {:error, term()}
  def read(path) do
    case File.read(path) do
      {:ok, body} ->
        records =
          body
          |> String.split("\n", trim: true)
          |> Enum.map(&JSON.decode!/1)

        {:ok, records}

      {:error, :enoent} ->
        {:ok, []}

      {:error, reason} ->
        {:error, reason}
    end
  end

  @doc """
  Resumes the latest snapshot for `id` from a JSONL file at `path`.
  """
  @spec resume(String.t(), String.t()) :: {:ok, t()} | {:error, term()}
  def resume(id, path) when is_binary(id) do
    case read(path) do
      {:ok, records} ->
        case records |> Enum.filter(&(&1["id"] == id)) |> List.last() do
          nil -> {:error, :not_found}
          record -> {:ok, from_record(record)}
        end

      {:error, reason} ->
        {:error, reason}
    end
  end

  @doc false
  def to_record(%__MODULE__{} = session) do
    session
    |> Map.from_struct()
    |> Map.update!(:history, fn history -> Enum.map(history, &normalize/1) end)
    |> Map.update!(:usage, &normalize/1)
  end

  defp normalize(term) when is_map(term) and not is_struct(term) do
    Map.new(term, fn {key, value} -> {to_string(key), normalize(value)} end)
  end

  defp normalize(term), do: term

  defp from_record(record) when is_map(record) do
    %__MODULE__{
      id: record["id"],
      cwd: record["cwd"],
      config: record["config"] || %{},
      trusted: record["trusted"] || false,
      history: record["history"] || [],
      usage:
        (record["usage"] || %{})
        |> then(fn usage ->
          %{
            input_tokens: usage["input_tokens"] || 0,
            output_tokens: usage["output_tokens"] || 0
          }
        end),
      started_at: record["started_at"]
    }
  end

  defp generate_id do
    8 |> :crypto.strong_rand_bytes() |> Base.encode16(case: :lower)
  end
end
