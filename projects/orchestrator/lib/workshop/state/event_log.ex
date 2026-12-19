defmodule Workshop.State.EventLog do
  @moduledoc """
  Append-only SQLite event log (GenServer single writer).

  Schema:
    events(
      event_id INTEGER PRIMARY KEY AUTOINCREMENT,
      stream_id TEXT,
      version INTEGER,
      type TEXT,
      payload TEXT,          -- JSON (redacted)
      trace_id TEXT NULL,
      span_id TEXT NULL,
      actor TEXT,
      payload_hash TEXT,     -- sha256 of canonical JSON (redacted)
      created_at TEXT        -- ISO8601 UTC
    )
  UNIQUE(stream_id, version)
  INDEX(stream_id, event_id)

  PRAGMAs: journal_mode=WAL, synchronous=NORMAL, busy_timeout=5000, foreign_keys=ON
  Writes: BEGIN IMMEDIATE, one short transaction per append.
  Optimistic concurrency: version checked inside transaction.
  Redaction: every string in payload is redacted via Workshop.State.Redactor Port
  before insert; fail-closed on redactor unavailability.
  """

  # Event types (closed): task.submitted, task.completed, task.failed,
  # autonomy.promoted, autonomy.demoted
  use GenServer

  alias Workshop.State.Path
  alias Workshop.State.Redactor

  @spec start_link(keyword) :: GenServer.on_start()
  def start_link(opts \\ []) do
    db_path = Keyword.get(opts, :db_path, Path.default())
    name = Keyword.get(opts, :name, __MODULE__)
    redactor_name = Keyword.get(opts, :redactor_name, Redactor)

    GenServer.start_link(__MODULE__, %{db_path: db_path, redactor_name: redactor_name},
      name: name
    )
  end

  @spec append(String.t(), non_neg_integer, String.t(), map, map, atom() | pid()) ::
          {:ok, map} | {:error, :version_conflict | :redactor_unavailable}
  def append(stream_id, expected_version, type, payload, meta \\ %{}, name \\ __MODULE__) do
    GenServer.call(name, {:append, stream_id, expected_version, type, payload, meta})
  end

  @spec append_next(String.t(), String.t(), map, map, atom() | pid()) ::
          {:ok, map} | {:error, :redactor_unavailable}
  def append_next(stream_id, type, payload, meta \\ %{}, name \\ __MODULE__) do
    GenServer.call(name, {:append_next, stream_id, type, payload, meta})
  end

  @spec read_stream(String.t(), atom() | pid()) :: {:ok, [map]} | {:error, term}
  def read_stream(stream_id, name \\ __MODULE__) do
    GenServer.call(name, {:read_stream, stream_id})
  end

  @spec read_all(non_neg_integer, atom() | pid()) :: {:ok, [map]} | {:error, term}
  def read_all(after_event_id, name \\ __MODULE__) do
    GenServer.call(name, {:read_all, after_event_id})
  end

  @impl true
  def init(state) do
    :ok = Path.ensure_dir(state.db_path)

    case Exqlite.Sqlite3.open(state.db_path) do
      {:ok, conn} ->
        :ok = configure_pragmas(conn)
        :ok = ensure_schema(conn)
        state = Map.put(state, :conn, conn)
        state = Map.put(state, :redactor_name, state.redactor_name)
        {:ok, state}

      {:error, reason} ->
        {:stop, reason}

      other ->
        {:stop, other}
    end
  end

  @impl true
  def handle_call({:append, stream_id, expected_version, type, payload, meta}, _from, state) do
    # Redact payload before insert (fail-closed)
    case Redactor.redact(payload, state.redactor_name) do
      {:ok, redacted_payload} ->
        case in_transaction(state.conn, fn conn ->
               do_append(conn, stream_id, expected_version, type, redacted_payload, meta)
             end) do
          {:ok, event} ->
            {:reply, {:ok, event}, state}

          {:error, :version_conflict} ->
            {:reply, {:error, :version_conflict}, state}

          {:error, reason} ->
            {:reply, {:error, reason}, state}
        end

      {:error, :redactor_unavailable} ->
        {:reply, {:error, :redactor_unavailable}, state}
    end
  end

  @impl true
  def handle_call({:append_next, stream_id, type, payload, meta}, _from, state) do
    case Redactor.redact(payload, state.redactor_name) do
      {:ok, redacted_payload} ->
        case in_transaction(state.conn, fn conn ->
               do_append_next(conn, stream_id, type, redacted_payload, meta)
             end) do
          {:ok, event} ->
            {:reply, {:ok, event}, state}

          {:error, reason} ->
            {:reply, {:error, reason}, state}
        end

      {:error, :redactor_unavailable} ->
        {:reply, {:error, :redactor_unavailable}, state}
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

  defp configure_pragmas(conn) do
    Enum.each(
      [
        "PRAGMA journal_mode = WAL",
        "PRAGMA synchronous = NORMAL",
        "PRAGMA busy_timeout = 5000",
        "PRAGMA foreign_keys = ON"
      ],
      fn pragma ->
        case Exqlite.Sqlite3.execute(conn, pragma) do
          :ok -> :ok
          {:error, reason} -> raise "PRAGMA failed: #{inspect(reason)}"
          other -> raise "Unexpected PRAGMA result: #{inspect(other)}"
        end
      end
    )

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

  defp do_append(conn, stream_id, expected_version, type, payload, meta) do
    current_version =
      case execute_query(
             conn,
             "SELECT COALESCE(MAX(version), 0) FROM events WHERE stream_id = ?",
             [stream_id]
           ) do
        {:ok, [[v]]} ->
          v

        {:ok, []} ->
          0

        {:error, e} ->
          # Return the actual error, not :version_conflict
          {:error, e}
      end

    if current_version != expected_version do
      {:error, :version_conflict}
    else
      version = expected_version + 1
      payload_json = JSON.encode!(payload)
      payload_hash = payload_hash(payload_json)
      created_at = DateTime.utc_now() |> DateTime.to_iso8601()
      actor = Map.get(meta, :actor, "system")
      trace_id = Map.get(meta, :trace_id)
      span_id = Map.get(meta, :span_id)

      case execute_query(
             conn,
             "INSERT INTO events (stream_id, version, type, payload, trace_id, span_id, actor, payload_hash, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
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
             ]
           ) do
        {:ok, _} ->
          event_id = last_insert_rowid(conn)

          %{
            event_id: event_id,
            stream_id: stream_id,
            version: version,
            type: type,
            payload: JSON.decode!(payload_json),
            trace_id: trace_id,
            span_id: span_id,
            actor: actor,
            payload_hash: payload_hash,
            created_at: created_at
          }
          |> then(&{:ok, &1})

        {:error, reason} ->
          {:error, reason}
      end
    end
  end

  defp do_append_next(conn, stream_id, type, payload, meta) do
    current_version =
      case execute_query(
             conn,
             "SELECT COALESCE(MAX(version), 0) FROM events WHERE stream_id = ?",
             [stream_id]
           ) do
        {:ok, [[v]]} -> v
        {:ok, []} -> 0
        {:error, e} -> {:error, e}
      end

    case current_version do
      {:error, e} ->
        {:error, e}

      v when is_integer(v) ->
        version = v + 1
        payload_json = JSON.encode!(payload)
        payload_hash = payload_hash(payload_json)
        created_at = DateTime.utc_now() |> DateTime.to_iso8601()
        actor = Map.get(meta, :actor, "system")
        trace_id = Map.get(meta, :trace_id)
        span_id = Map.get(meta, :span_id)

        case execute_query(
               conn,
               "INSERT INTO events (stream_id, version, type, payload, trace_id, span_id, actor, payload_hash, created_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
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
               ]
             ) do
          {:ok, _} ->
            event_id = last_insert_rowid(conn)

            %{
              event_id: event_id,
              stream_id: stream_id,
              version: version,
              type: type,
              payload: JSON.decode!(payload_json),
              trace_id: trace_id,
              span_id: span_id,
              actor: actor,
              payload_hash: payload_hash,
              created_at: created_at
            }
            |> then(&{:ok, &1})

          {:error, reason} ->
            {:error, reason}
        end
    end
  end

  defp last_insert_rowid(conn) do
    {:ok, [[rowid]]} = execute_query(conn, "SELECT last_insert_rowid()", [])
    rowid
  end

  defp payload_hash(data) do
    :crypto.hash(:sha256, data)
    |> Base.encode16(case: :lower)
  end

  defp do_read_stream(conn, stream_id) do
    sql = """
    SELECT event_id, stream_id, version, type, payload, trace_id, span_id, actor, payload_hash, created_at
    FROM events WHERE stream_id = ? ORDER BY event_id
    """

    case execute_query(conn, sql, [stream_id]) do
      {:ok, rows} ->
        {:ok, Enum.map(rows, &row_to_event/1)}

      {:error, reason} ->
        {:error, reason}
    end
  end

  defp do_read_all(conn, after_event_id) do
    sql = """
    SELECT event_id, stream_id, version, type, payload, trace_id, span_id, actor, payload_hash, created_at
    FROM events WHERE event_id > ? ORDER BY event_id
    """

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
      payload: JSON.decode!(payload),
      trace_id: trace_id,
      span_id: span_id,
      actor: actor,
      payload_hash: payload_hash,
      created_at: created_at
    }
  end

  defp in_transaction(conn, fun) do
    case Exqlite.Sqlite3.execute(conn, "BEGIN IMMEDIATE;") do
      :ok ->
        try do
          result = fun.(conn)

          case result do
            {:error, _reason} ->
              Exqlite.Sqlite3.execute(conn, "ROLLBACK;")
              result

            _ ->
              case Exqlite.Sqlite3.execute(conn, "COMMIT;") do
                :ok ->
                  result

                {:error, _} ->
                  Exqlite.Sqlite3.execute(conn, "ROLLBACK;")
                  {:error, :commit_failed}
              end
          end
        catch
          kind, reason ->
            Exqlite.Sqlite3.execute(conn, "ROLLBACK;")
            {:error, {kind, reason}}
        end

      {:error, reason} ->
        {:error, reason}
    end
  end

  @spec execute_query(Exqlite.Sqlite3.db(), String.t(), list()) ::
          {:ok, [list()]} | {:error, term}
  defp execute_query(conn, sql, params) do
    case Exqlite.Sqlite3.prepare(conn, sql) do
      {:ok, statement} ->
        try do
          :ok = Exqlite.Sqlite3.bind(statement, params)
          rows = collect_rows(conn, statement)
          {:ok, rows}
        after
          Exqlite.Sqlite3.release(conn, statement)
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
