-- One flat row per OTLP span, across all run traces.
-- {{TRACE_GLOB}} is substituted by EvalPipeline from its own runs_dir setting;
-- only an internal path is interpolated (never request/model input).
--
-- DuckDB infers each attribute's `value` struct from the first file it reads, and
-- OTLP attributes are heterogeneous (intValue / stringValue / boolValue), so we
-- re-serialize the span to JSON and extract attributes/events with json_extract_*.

CREATE OR REPLACE VIEW spans AS
SELECT
    regexp_extract(filename, 'runs/([^/]+)/trace[.]otlp[.]json$', 1) AS run_id,
    to_json(span) AS span_json,
    CAST(json_extract_string(to_json(span), '$.name') AS VARCHAR) AS span_name,
    CAST(json_extract_string(to_json(span), '$.startTimeUnixNano') AS BIGINT) AS start_ns,
    CAST(json_extract_string(to_json(span), '$.endTimeUnixNano') AS BIGINT) AS end_ns,
    CAST(json_extract_string(to_json(span), '$.status.code') AS VARCHAR) AS status_code,
    CAST(json_extract(to_json(span), '$.attributes') AS JSON) AS attributes_json,
    CAST(json_extract(to_json(span), '$.events') AS JSON) AS events_json,
    CAST(span_table.span_ordinal AS BIGINT) AS span_ordinal
FROM read_json_auto('{{TRACE_GLOB}}', filename = true, maximum_object_size = 100000000) AS trace_file,
     UNNEST(trace_file.resourceSpans) AS resource_span,
     UNNEST(resource_span.scopeSpans) AS scope_span,
     UNNEST(scope_span.spans) WITH ORDINALITY AS span_table(span, span_ordinal)
