defmodule Workshop.State.EventLog do
  @moduledoc """
  Append-only SQLite event log (GenServer single writer).

  Schema:
    events(
      event_id INTEGER PRIMARY KEY AUTOINCREMENT,
      stream_id TEXT,
      version INTEGER,
      type TEXT,
      payload TEXT,          -- JSON
      trace_id TEXT NULL,
      span_id TEXT NULL,
      actor TEXT,
      payload_hash TEXT,     -- sha256 of canonical JSON
      created_at TEXT        -- ISO8601 UTC
    )
  UNIQUE(stream_id, version)
  INDEX(stream_id, event_id)

  PRAGMAs: journal_mode=WAL, synchronous=NORMAL, busy_timeout=5000, foreign_keys=ON
  Writes: BEGIN IMMEDIATE, one short transaction per append.
  """

  use GenServer

  alias Workshop.State.Path
  alias Jason

  # Public API

  @spec start_link(keyword) :: GenServer.on_start()
  def start_link(opts \\ []) do
    db_path = Keyword.get(opts, :db_path, Path.default())
    name = Keyword.get(opts, :name, __MODULE__)
    GenServer.start_link(__MODULE__, %{db_path: db_path}, name: name)
  end

  @spec append(String.t(), non_neg_integer, String.t(), map, map, atom() | pid()) ::
          {:ok, map} | {:error, :version_conflict}
  def append(stream_id, expected_version, type, payload, meta \\ %{}, name \\ __MODULE__) do
    GenServer.call(name, {:append, stream_id, expected_version, type, payload, meta})
  end

  @spec read_stream(String.t(), atom() | pid()) :: {:ok, [map]} | {:error, term}
  def read_stream(stream_id, name \\ __MODULE__) do
    GenServer.call(name, {:read_stream, stream_id})
  end

  @spec read_all(non_neg_integer, atom() | pid()) :: {:ok, [map]} | {:error, term}
  def read_all(after_event_id, name \\ __MODULE__) do
    GenServer.call(name, {:read_all, after_event_id})
  end

  # GenServer callbacks

  @impl true
  def init(state) do
    :ok = Path.ensure_dir(state.db_path)

    case Exqlite.Sqlite3.open(state.db_path) do
      {:ok, conn} ->
        :ok = configure_pragmas(conn)
        :ok = ensure_schema(conn)
        {:ok, Map.put(state, :conn, conn)}

      {:error, reason} ->
        {:stop, reason}

      other ->
        {:stop, other}
    end
  end

  @impl true
  def handle_call({:append, stream_id, expected_version, type, payload, meta}, _from, state) do
    case do_append(state.conn, stream_id, expected_version, type, payload, meta) do
      {:ok, event} ->
        {:reply, {:ok, event}, state}

      {:error, :version_conflict} ->
        {:reply, {:error, :version_conflict}, state}

      {:error, reason} ->
        {:reply, {:error, reason}, state}
    end
  end

  @impl true
  def handle_call({:read_stream, stream_id}, _from, state) do
    case do_read_stream(state.conn, stream_id) do
      {:ok, events} -> {:reply, {:ok, events}, state}
      {:error, reason} -> {:reply, {:error, reason}, state}
    end
  end

  @impl true
  def handle_call({:read_all, after_event_id}, _from, state) do
    case do_read_all(state.conn, after_event_id) do
      {:ok, events} -> {:reply, {:ok, events}, state}
      {:error, reason} -> {:reply, {:error, reason}, state}
    end
  end

  # Private: schema & pragmas

  defp configure_pragmas(conn) do
    pragmas = [
      "PRAGMA journal_mode = WAL",
      "PRAGMA synchronous = NORMAL",
      "PRAGMA busy_timeout = 5000",
      "PRAGMA foreign_keys = ON"
    ]

    Enum.each(pragmas, fn pragma ->
      case Exqlite.Sqlite3.execute(conn, pragma) do
        :ok -> :ok
        {:error, reason} -> raise "PRAGMA failed: #{inspect(reason)}"
        other -> raise "Unexpected PRAGMA result: #{inspect(other)}"
      end
    end)

    :ok
  end

  defp ensure_schema(conn) do
    sql = """
    CREATE TABLE IF NOT EXISTS events (
      event_id INTEGER PRIMARY KEY AUTOINCREMENT,
      stream_id TEXT NOT NULL,
      version INTEGER NOT NULL,
      type TEXT NOT NULL,
      payload TEXT NOT NULL,
      trace_id TEXT,
      span_id TEXT,
      actor TEXT NOT NULL,
      payload_hash TEXT NOT NULL,
      created_at TEXT NOT NULL
    );
    CREATE UNIQUE INDEX IF NOT EXISTS idx_events_stream_version ON events(stream_id, version);
    CREATE INDEX IF NOT EXISTS idx_events_stream_id ON events(stream_id, event_id);
    """

    case Exqlite.Sqlite3.execute(conn, sql) do
      :ok -> :ok
      {:error, reason} -> raise "Schema creation failed: #{inspect(reason)}"
      other -> raise "Unexpected schema result: #{inspect(other)}"
    end
  end

  # Private: append

  defp do_append(conn, stream_id, expected_version, type, payload, meta) do
    payload_json = Jason.encode!(payload)
    payload_hash = blake3_hash(payload_json)
    created_at = DateTime.utc_now() |> DateTime.to_iso8601()
    actor = Map.get(meta, :actor, "system")
    trace_id = Map.get(meta, :trace_id)
    span_id = Map.get(meta, :span_id)
    version = expected_version + 1

    # Execute in a single transaction
    case execute_transaction(conn, [
           {"INSERT INTO events (stream_id, version, type, payload, trace_id, span_id, actor, payload_hash, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
            [
              stream_id,
              version,
              type,
              payload_json,
              trace_id,
              span_id,
              actor,
              payload_hash,
              created_at
            ]}
         ]) do
      :ok ->
        event = %{
          event_id: last_insert_rowid(conn),
          stream_id: stream_id,
          version: version,
          type: type,
          payload: payload,
          trace_id: trace_id,
          span_id: span_id,
          actor: actor,
          payload_hash: payload_hash,
          created_at: created_at
        }

        {:ok, event}

      {:error, reason} ->
        if is_binary(reason) and
             (String.contains?(reason, "constraint") or String.contains?(reason, "UNIQUE")) do
          {:error, :version_conflict}
        else
          {:error, reason}
        end
    end
  end

  defp last_insert_rowid(conn) do
    {:ok, [[rowid]]} = execute_query(conn, "SELECT last_insert_rowid()", [])
    rowid
  end

  defp blake3_hash(data) do
    :erlang.binary_to_list(:crypto.hash(:sha256, data))
    |> Enum.map(&(Integer.to_string(&1, 16) |> String.pad_leading(2, "0")))
    |> Enum.join()
    |> String.slice(0, 64)
  end

  # Private: read

  defp do_read_stream(conn, stream_id) do
    sql =
      "SELECT event_id, stream_id, version, type, payload, trace_id, span_id, actor, payload_hash, created_at FROM events WHERE stream_id = ? ORDER BY event_id"

    case execute_query(conn, sql, [stream_id]) do
      {:ok, rows} ->
        {:ok, Enum.map(rows, &row_to_event/1)}

      {:error, reason} ->
        {:error, reason}
    end
  end

  defp do_read_all(conn, after_event_id) do
    sql =
      "SELECT event_id, stream_id, version, type, payload, trace_id, span_id, actor, payload_hash, created_at FROM events WHERE event_id > ? ORDER BY event_id"

    case execute_query(conn, sql, [after_event_id]) do
      {:ok, rows} ->
        {:ok, Enum.map(rows, &row_to_event/1)}

      {:error, reason} ->
        {:error, reason}
    end
  end

  defp row_to_event([
         event_id,
         stream_id,
         version,
         type,
         payload,
         trace_id,
         span_id,
         actor,
         payload_hash,
         created_at
       ]) do
    %{
      event_id: event_id,
      stream_id: stream_id,
      version: version,
      type: type,
      payload: Jason.decode!(payload),
      trace_id: trace_id,
      span_id: span_id,
      actor: actor,
      payload_hash: payload_hash,
      created_at: created_at
    }
  end

  # Low-level SQLite helpers

  @spec execute_query(Exqlite.Sqlite3.db(), String.t(), list()) ::
          {:ok, [list()]} | {:error, term}
  defp execute_query(conn, sql, params) do
    case Exqlite.Sqlite3.prepare(conn, sql) do
      {:ok, statement} ->
        try do
          :ok = Exqlite.Sqlite3.bind(conn, statement, params)
          rows = collect_rows(conn, statement)
          {:ok, rows}
        after
          Exqlite.Sqlite3.release(conn, statement)
        end

      {:error, reason} ->
        {:error, reason}
    end
  end

  @spec execute_transaction(Exqlite.Sqlite3.db(), list()) ::
          :ok | {:error, :constraint} | {:error, term}
  defp execute_transaction(conn, statements) do
    # Start transaction
    case Exqlite.Sqlite3.execute(conn, "BEGIN IMMEDIATE;") do
      :ok ->
        try do
          Enum.reduce_while(statements, :ok, fn stmt, _acc ->
            case stmt do
              sql when is_binary(sql) ->
                case Exqlite.Sqlite3.execute(conn, sql) do
                  :ok -> {:cont, :ok}
                  {:error, reason} -> {:halt, {:error, reason}}
                end

              {sql, params} ->
                case Exqlite.Sqlite3.prepare(conn, sql) do
                  {:ok, statement} ->
                    try do
                      :ok = Exqlite.Sqlite3.bind(conn, statement, params)

                      case Exqlite.Sqlite3.step(conn, statement) do
                        :done ->
                          {:cont, :ok}

                        {:error, :constraint} ->
                          {:halt, {:error, :constraint}}

                        {:error, reason} ->
                          {:halt, {:error, reason}}

                        _ ->
                          {:halt, {:error, :unexpected_step_result}}
                      end
                    after
                      Exqlite.Sqlite3.release(conn, statement)
                    end

                  {:error, reason} ->
                    {:halt, {:error, reason}}
                end
            end
          end)
        after
          # Always attempt to commit or rollback
          case Exqlite.Sqlite3.execute(conn, "COMMIT;") do
            :ok ->
              :ok

            {:error, _} ->
              # If commit fails, try rollback
              Exqlite.Sqlite3.execute(conn, "ROLLBACK;")
          end
        end

      {:error, reason} ->
        {:error, reason}
    end
  end

  defp collect_rows(conn, statement) do
    collect_rows_loop(conn, statement, [])
  end

  defp collect_rows_loop(conn, statement, acc) do
    case Exqlite.Sqlite3.step(conn, statement) do
      {:row, row} ->
        collect_rows_loop(conn, statement, [row | acc])

      :done ->
        Enum.reverse(acc)

      {:error, reason} ->
        {:error, reason}
    end
  end
end
