-- Per-run tool/LLM spans; Python aggregates them into RunMetrics.
-- `status_code` is the OTLP enum string ('STATUS_CODE_ERROR'), not a numeric code.
-- attributes_json is an OTLP JSON array: [{"key": ..., "value": {"intValue": "..."}}].

SELECT run_id, span_name, status_code, start_ns, end_ns, attributes_json
FROM spans
WHERE run_id = ?
  AND span_name IN ('tool.call', 'llm.call')
ORDER BY run_id, start_ns, span_ordinal
