defmodule Workshop.Escalation.Packet do
  @moduledoc """
  Pure escalation packet with required fields and completeness check.

  Fields per SPEC-H62 §5:
  - question: the single decision question for the human
  - options: allowed answers (e.g., ["resume", "close"])
  - recommendation: implementer's recommended action with rationale
  - summary: short context (what, why, risk, rollback)
  - spec_links: list of {spec_id, section} tuples
  - task_links: list of task_ids
  - evidence_hashes: list of receipt/event hashes
  - diff_refs: list of artifact refs (blake3 hashes)
  - paths_tried: list of approaches attempted
  - risk: :low | :medium | :high | :critical
  - rollback: description of rollback procedure
  - deadline: ISO8601 UTC when this escalation expires

  An incomplete packet cannot be opened (fail-closed).
  """

  @type t :: %__MODULE__{
          question: String.t(),
          options: [String.t()],
          recommendation: String.t(),
          summary: String.t(),
          spec_links: [{String.t(), String.t()}],
          task_links: [String.t()],
          evidence_hashes: [String.t()],
          diff_refs: [String.t()],
          paths_tried: [String.t()],
          risk: :low | :medium | :high | :critical,
          rollback: String.t(),
          # ISO8601 UTC
          deadline: String.t()
        }

  @enforce_keys [
    :question,
    :options,
    :recommendation,
    :summary,
    :spec_links,
    :task_links,
    :evidence_hashes,
    :diff_refs,
    :paths_tried,
    :risk,
    :rollback,
    :deadline
  ]
  defstruct @enforce_keys

  @required_fields @enforce_keys

  @spec new(map()) :: {:ok, t()} | {:error, :missing_fields, [atom()]}
  def new(params) do
    missing =
      @required_fields
      |> Enum.reject(&Map.has_key?(params, &1))

    if missing == [] do
      {:ok, struct(__MODULE__, params)}
    else
      {:error, :missing_fields, missing}
    end
  end

  @spec completeness(t()) :: {:ok, :complete} | {:error, :incomplete, [atom()]}
  def completeness(packet) do
    # diff_refs can be empty (no diffs yet); all other list fields must be non-empty
    optional_empty_fields = [:diff_refs]

    missing =
      @required_fields
      |> Enum.filter(fn field ->
        value = Map.get(packet, field)

        is_nil(value) or
          (is_binary(value) and value == "") or
          (is_list(value) and value == [] and field not in optional_empty_fields)
      end)

    if missing == [] do
      {:ok, :complete}
    else
      {:error, :incomplete, missing}
    end
  end

  @spec validate_deadline(String.t()) :: {:ok, DateTime.t()} | {:error, :invalid_deadline}
  def validate_deadline(deadline_str) do
    case DateTime.from_iso8601(deadline_str) do
      {:ok, dt, _offset} -> {:ok, dt}
      {:error, _reason} -> {:error, :invalid_deadline}
    end
  end

  @spec is_expired(t()) :: boolean()
  def is_expired(packet) do
    case validate_deadline(packet.deadline) do
      {:ok, deadline_dt} ->
        DateTime.compare(DateTime.utc_now(), deadline_dt) == :gt

      {:error, _} ->
        # Invalid deadline = treat as expired (fail-closed)
        true
    end
  end
end
