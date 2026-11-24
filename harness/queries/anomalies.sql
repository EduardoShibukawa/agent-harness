-- Hook decisions recorded as span events. Canonical shape: a `hook.pre` /
-- `hook.post` event whose `hkit.decision` attribute holds the decision. Legacy
-- shape: an event named `hkit.decision` whose first attribute holds it. Both
-- event names and attribute keys are bounded internal constants (never user
-- input). One row per (run_id, decision, count).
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
WHERE event_json IS NOT NULL
  AND (
    CAST(json_extract_string(event_json, '$.name') AS VARCHAR) = 'hkit.decision'
    OR (
        CAST(json_extract_string(event_json, '$.name') AS VARCHAR) IN ('hook.pre', 'hook.post')
        AND CAST(json_extract_string(event_json, '$.attributes[0].key') AS VARCHAR) = 'hkit.decision'
    )
  )
GROUP BY 1, 2
