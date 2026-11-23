-- Hook decisions recorded as span events. The event name is a bounded internal
-- constant (never user input). One row per (run_id, decision, count).
-- Python folds every non-'deny' decision into hook_allows, 'deny' into hook_denies.

SELECT
    run_id,
    CAST(json_extract_string(event_json, '$.attributes[0].value.stringValue') AS VARCHAR) AS decision,
    count(*) AS decisions
FROM (
    SELECT run_id, json_extract(events_json, '$[*]') AS events
    FROM spans
    WHERE run_id = ?
) AS run_spans,
     UNNEST(events) AS event_table(event_json)
WHERE CAST(json_extract_string(event_json, '$.name') AS VARCHAR) = 'hkit.decision'
  AND event_json IS NOT NULL
GROUP BY 1, 2
