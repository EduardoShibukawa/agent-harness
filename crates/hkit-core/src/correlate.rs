//! Span correlation for one harness run: group OTLP spans by `run_id`/`trace_id`
//! and surface structural anomalies (orphans, cycles, sampling gaps).
//!
//! Pure and sans-I/O: the CLI reads `trace.otlp.json` and hands the span array
//! to [`correlate_spans`]. The run id resolves from the root `agent.task` span
//! (`orca.run_id`), falling back to any span's `orca.run_id` attribute and then
//! to the `orcarun` tracestate key, matching `hkit run start`'s seeding.

use crate::otel::attr;
use serde_json::Value;
use std::collections::{HashMap, HashSet};

/// Tracestate key seeded by `hkit_core::otel::start_root_trace` for the run.
const TRACESTATE_RUN_KEY: &str = "orcarun";
/// Tracestate key seeded by `hkit_core::otel::start_root_trace` for the Orca session.
const TRACESTATE_SESSION_KEY: &str = "orcasess";
/// Root span name emitted by `start_root_trace`.
const ROOT_SPAN_NAME: &str = "agent.task";

/// Correlation result for one run's spans.
#[derive(Debug, Clone, PartialEq)]
pub struct RunCorrelation {
    /// Resolved run id (`orca.run_id` root attribute, else `orcarun` tracestate).
    pub run_id: String,
    /// Resolved Orca session id (`orca.session_id` attribute, else `orcasess` tracestate).
    pub session_id: Option<String>,
    /// Trace id every span must share; `None` when no spans carry one.
    pub trace_id: Option<String>,
    /// Root span id when the `agent.task` span is present.
    pub root_span_id: Option<String>,
    /// Distinct span names with counts, sorted by name for stable output.
    pub span_kinds: Vec<(String, u64)>,
    /// Spans whose parent is missing from the trace (excluding the root).
    pub orphan_spans: Vec<String>,
    /// Span ids participating in a parent cycle.
    pub cycle_spans: Vec<String>,
    /// Largest gap between consecutive span starts, in milliseconds.
    pub time_gap_ms: f64,
    /// Root-span duration (fallback: last end − first start), milliseconds.
    pub duration_ms: f64,
    /// Total correlated spans.
    pub span_count: usize,
    /// Distinct trace ids observed; more than one means cross-trace leakage.
    pub trace_ids: Vec<String>,
}

/// Keep only the last emission of each span (same `spanId` and `name`).
/// Adapters reopen an `agent.task` root span after an idle pause by re-exporting
/// it under the same id; the later occurrence carries the authoritative
/// `endTimeUnixNano` and must replace the earlier paused one instead of being
/// double-counted. The name guard keeps distinct synthetic spans that happen
/// to share an id from collapsing into one another.
fn dedupe_last_by_span_id(spans: &[Value]) -> Vec<&Value> {
    let key = |span: &Value| -> Option<(String, String)> {
        let id = span
            .get("spanId")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())?;
        let name = span
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("unknown");
        Some((id.to_string(), name.to_string()))
    };
    let mut last: HashMap<(String, String), usize> = HashMap::new();
    for (index, span) in spans.iter().enumerate() {
        if let Some(k) = key(span) {
            last.insert(k, index);
        }
    }
    spans
        .iter()
        .enumerate()
        .filter(|(index, span)| key(span).is_none_or(|k| last.get(&k).copied() == Some(*index)))
        .map(|(_, span)| span)
        .collect()
}

/// Correlate OTLP spans of one run: resolve ids, classify spans, detect
/// orphans/cycles/time gaps. Accepts the flat span maps produced by
/// [`crate::otel::read_otlp_jsonl`]. Spans are deduplicated last-wins-by-spanId
/// before any counting so reopened roots are not double-counted.
pub fn correlate_spans(spans: &[Value]) -> RunCorrelation {
    let deduped = dedupe_last_by_span_id(spans);
    let mut run_id = String::new();
    let mut session_id: Option<String> = None;
    let mut trace_ids: Vec<String> = Vec::new();
    let mut span_kinds: HashMap<String, u64> = HashMap::new();
    let mut span_ids: HashMap<String, ()> = HashMap::new();
    let mut parents: Vec<(String, String)> = Vec::new();
    let mut starts: Vec<(u128, String)> = Vec::new();
    let mut ends: Vec<(u128, String)> = Vec::new();
    let mut root_span_id = None;
    let mut root_start = None;
    let mut root_end = None;

    for span in &deduped {
        let name = span
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("unknown")
            .to_string();
        *span_kinds.entry(name.clone()).or_default() += 1;
        if run_id.is_empty() {
            if let Some(id) = attr(span, "orca.run_id") {
                run_id = id.to_string();
            }
        }
        if session_id.is_none() {
            if let Some(id) = attr(span, "orca.session_id").or_else(|| attr(span, "orcasess")) {
                session_id = Some(id.to_string());
            }
        }
        if let Some(id) = span.get("traceId").and_then(Value::as_str) {
            if !trace_ids.iter().any(|t| t == id) {
                trace_ids.push(id.to_string());
            }
        }
        let span_id = span
            .get("spanId")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if !span_id.is_empty() {
            span_ids.insert(span_id.clone(), ());
        }
        if let Some(parent) = span.get("parentSpanId").and_then(Value::as_str) {
            if !parent.is_empty() && parent != "0000000000000000" {
                parents.push((span_id.clone(), parent.to_string()));
            }
        }
        let start = span
            .get("startTimeUnixNano")
            .and_then(Value::as_str)
            .and_then(|s| s.parse::<u128>().ok())
            .unwrap_or(0);
        let end = span
            .get("endTimeUnixNano")
            .and_then(Value::as_str)
            .and_then(|s| s.parse::<u128>().ok())
            .unwrap_or(start);
        if name == ROOT_SPAN_NAME && root_span_id.is_none() {
            root_span_id = Some(span_id.clone());
            root_start = Some(start);
            root_end = Some(end);
        }
        starts.push((start, span_id.clone()));
        ends.push((end, span_id));
    }

    if session_id.is_none() {
        session_id = tracestate_session_id(spans);
    }
    if run_id.is_empty() {
        run_id = tracestate_run_id(spans)
            .or_else(|| session_id.clone())
            .unwrap_or_default();
    }
    trace_ids.sort();
    let trace_id = trace_ids.first().cloned();
    let orphan_spans = orphan_span_ids(&parents, &span_ids);
    let cycle_spans = cycle_span_ids(&parents);
    let time_gap_ms = max_time_gap_ms(&mut starts);
    let duration_ms = root_duration_ms(root_start, root_end, &mut ends);
    RunCorrelation {
        run_id,
        session_id,
        trace_id,
        root_span_id,
        span_kinds: sorted_kinds(&span_kinds),
        orphan_spans,
        cycle_spans,
        time_gap_ms,
        duration_ms,
        span_count: deduped.len(),
        trace_ids,
    }
}

/// Orphans: child span ids whose parent id is absent from the trace.
fn orphan_span_ids(parents: &[(String, String)], known: &HashMap<String, ()>) -> Vec<String> {
    let mut orphans: Vec<String> = parents
        .iter()
        .filter(|(_, parent)| !known.contains_key(parent))
        .map(|(child, _)| child.clone())
        .collect();
    orphans.sort();
    orphans.dedup();
    orphans
}

/// Cycle detection over the parent links (iterative coloring, no recursion).
fn cycle_span_ids(parents: &[(String, String)]) -> Vec<String> {
    let mut parent_of: HashMap<&str, &str> = HashMap::new();
    for (child, parent) in parents {
        parent_of.insert(child.as_str(), parent.as_str());
    }
    let mut state: HashMap<&str, u8> = HashMap::new(); // 1 = visiting, 2 = done
    let mut cycles: HashSet<String> = HashSet::new();
    for (child, _) in parents {
        let mut path: Vec<&str> = Vec::new();
        let mut cursor: &str = child.as_str();
        loop {
            match state.get(cursor) {
                Some(2) => break,
                Some(1) => {
                    if let Some(pos) = path.iter().position(|s| *s == cursor) {
                        cycles.extend(path[pos..].iter().map(|s| (*s).to_string()));
                    }
                    break;
                }
                Some(_) => break,
                None => {
                    state.insert(cursor, 1);
                    path.push(cursor);
                    match parent_of.get(cursor) {
                        Some(next) => cursor = next,
                        None => break,
                    }
                }
            }
        }
        for node in &path {
            state.insert(node, 2);
        }
    }
    let mut cycles: Vec<String> = cycles.into_iter().collect();
    cycles.sort();
    cycles
}

/// Largest gap between consecutive span start times, in milliseconds.
fn max_time_gap_ms(starts: &mut [(u128, String)]) -> f64 {
    starts.sort_by_key(|(t, _)| *t);
    starts
        .windows(2)
        .map(|pair| pair[1].0.saturating_sub(pair[0].0))
        .max()
        .map(|gap| gap as f64 / 1_000_000.0)
        .unwrap_or(0.0)
}

/// Root span duration when present; else last end − first start.
fn root_duration_ms(
    root_start: Option<u128>,
    root_end: Option<u128>,
    ends: &mut [(u128, String)],
) -> f64 {
    if let (Some(start), Some(end)) = (root_start, root_end) {
        return end.saturating_sub(start) as f64 / 1_000_000.0;
    }
    if ends.is_empty() {
        return 0.0;
    }
    ends.sort_by_key(|(t, _)| *t);
    let last = ends[ends.len() - 1].0;
    let first = ends[0].0;
    last.saturating_sub(first) as f64 / 1_000_000.0
}

fn sorted_kinds(kinds: &HashMap<String, u64>) -> Vec<(String, u64)> {
    let mut kinds: Vec<(String, u64)> = kinds
        .iter()
        .map(|(name, count)| (name.clone(), *count))
        .collect();
    kinds.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.cmp(&a.1)));
    kinds
}

/// Extract the seeded `orcarun`/`orcasess` value from a span's `traceState` field.
fn tracestate_run_id(spans: &[Value]) -> Option<String> {
    spans
        .iter()
        .filter_map(|span| span.get("traceState").and_then(Value::as_str))
        .find_map(|state| {
            state.split(',').find_map(|pair| {
                let (key, value) = pair.split_once('=')?;
                (key.trim().eq_ignore_ascii_case(TRACESTATE_RUN_KEY)
                    || key.trim().eq_ignore_ascii_case(TRACESTATE_SESSION_KEY))
                .then(|| value.trim().to_string())
                .filter(|v| !v.is_empty())
            })
        })
}

/// Extract the seeded `orcasess` value from a span's `traceState` field.
fn tracestate_session_id(spans: &[Value]) -> Option<String> {
    spans
        .iter()
        .filter_map(|span| span.get("traceState").and_then(Value::as_str))
        .find_map(|state| {
            state.split(',').find_map(|pair| {
                let (key, value) = pair.split_once('=')?;
                key.trim()
                    .eq_ignore_ascii_case(TRACESTATE_SESSION_KEY)
                    .then(|| value.trim().to_string())
                    .filter(|v| !v.is_empty())
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn span(name: &str, span_id: &str, parent_id: &str, start_ns: u128, end_ns: u128) -> Value {
        json!({
            "name": name,
            "traceId": "4bf92f3577b34da6a3ce929d0e0e4736",
            "spanId": span_id,
            "parentSpanId": parent_id,
            "startTimeUnixNano": start_ns.to_string(),
            "endTimeUnixNano": end_ns.to_string(),
            "traceState": "orcarun=run_corr",
            "attributes": [{"key": "orca.run_id", "value": {"stringValue": "run_corr"}}],
            "events": [],
        })
    }

    #[test]
    fn correlates_root_children_and_reports_kinds() {
        let spans = vec![
            span(
                "agent.task",
                "aaa",
                "0000000000000000",
                1_000_000_000,
                3_000_000_000,
            ),
            span("tool.call", "bbb", "aaa", 1_100_000_000, 1_200_000_000),
            span("tool.call", "ccc", "aaa", 1_300_000_000, 1_500_000_000),
            span("llm.call", "ddd", "bbb", 1_150_000_000, 1_900_000_000),
        ];
        let correlation = correlate_spans(&spans);
        assert_eq!(correlation.run_id, "run_corr");
        assert_eq!(
            correlation.trace_id.as_deref(),
            Some("4bf92f3577b34da6a3ce929d0e0e4736")
        );
        assert_eq!(correlation.root_span_id.as_deref(), Some("aaa"));
        assert_eq!(correlation.span_count, 4);
        assert_eq!(correlation.span_kinds.len(), 3);
        assert!(correlation.orphan_spans.is_empty());
        assert!(correlation.cycle_spans.is_empty());
        assert!((correlation.duration_ms - 2000.0).abs() < 0.001);
    }

    #[test]
    fn detects_orphans_and_cycles() {
        let mut spans = vec![
            span("agent.task", "aaa", "0000000000000000", 1, 10),
            span("tool.call", "bbb", "aaa", 2, 4),
        ];
        // Orphan: parent "zzz" does not exist.
        spans.push(span("llm.call", "ccc", "zzz", 3, 5));
        // True cycle: ddd -> bbb2 -> ddd (bbb2's parent is ddd, ddd's parent is bbb2).
        spans.push(json!({
            "name": "tool.call", "traceId": "4bf92f3577b34da6a3ce929d0e0e4736",
            "spanId": "ddd", "parentSpanId": "bbb2",
            "startTimeUnixNano": "5", "endTimeUnixNano": "6", "events": [],
        }));
        spans.push(json!({
            "name": "tool.call", "traceId": "4bf92f3577b34da6a3ce929d0e0e4736",
            "spanId": "bbb2", "parentSpanId": "ddd",
            "startTimeUnixNano": "7", "endTimeUnixNano": "8", "events": [],
        }));
        let correlation = correlate_spans(&spans);
        assert_eq!(correlation.orphan_spans, vec!["ccc".to_string()]);
        assert!(
            correlation.cycle_spans.contains(&"ddd".to_string()),
            "cycle: {:?}",
            correlation.cycle_spans
        );
        assert!(
            correlation.cycle_spans.contains(&"bbb2".to_string()),
            "cycle: {:?}",
            correlation.cycle_spans
        );
    }

    #[test]
    fn measures_time_gap_and_resolves_run_from_tracestate() {
        let mut a = span(
            "tool.call",
            "aaa",
            "0000000000000000",
            1_000_000_000,
            2_000_000_000,
        );
        a["attributes"] = json!([]);
        let mut b = span(
            "tool.call",
            "bbb",
            "0000000000000000",
            2_500_000_000,
            3_000_000_000,
        );
        b["attributes"] = json!([]);
        let correlation = correlate_spans(&[a, b]);
        assert_eq!(correlation.run_id, "run_corr", "falls back to tracestate");
        assert!(correlation.root_span_id.is_none());
        assert!((correlation.time_gap_ms - 1500.0).abs() < 0.001, "gap");
        assert!(
            (correlation.duration_ms - 1000.0).abs() < 0.001,
            "fallback: last end - first end"
        );
    }

    #[test]
    fn empty_input_yields_zeroed_correlation() {
        let correlation = correlate_spans(&[]);
        assert_eq!(correlation.run_id, "");
        assert_eq!(correlation.trace_id, None);
        assert_eq!(correlation.span_count, 0);
        assert_eq!(correlation.duration_ms, 0.0);
    }

    #[test]
    fn multiple_trace_ids_are_all_reported() {
        let mut other = span("tool.call", "eee", "0000000000000000", 1, 2);
        other["traceId"] = json!("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
        let correlation =
            correlate_spans(&[span("agent.task", "aaa", "0000000000000000", 1, 3), other]);
        assert_eq!(correlation.trace_ids.len(), 2);
    }

    #[test]
    fn last_wins_by_span_id_overrides_superseded_root_span() {
        let mut paused = span(
            "agent.task",
            "aaa",
            "0000000000000000",
            1_000_000_000,
            1_100_000_000,
        );
        paused["attributes"] = json!([{"key": "orca.run_id", "value": {"stringValue": "old_run"}}]);
        paused["traceState"] = json!("orcarun=old_run");
        let reopened = span(
            "agent.task",
            "aaa",
            "0000000000000000",
            1_000_000_000,
            3_000_000_000,
        );
        let child = span("tool.call", "bbb", "aaa", 1_200_000_000, 1_300_000_000);
        let correlation = correlate_spans(&[paused, reopened, child]);
        assert_eq!(
            correlation.run_id, "run_corr",
            "last occurrence supplies ids"
        );
        assert_eq!(correlation.span_count, 2, "superseded root is not counted");
        assert_eq!(
            correlation.span_kinds,
            vec![("agent.task".to_string(), 1), ("tool.call".to_string(), 1),]
        );
        assert_eq!(correlation.root_span_id.as_deref(), Some("aaa"));
        assert!(
            (correlation.duration_ms - 2000.0).abs() < 0.001,
            "reopened end time wins: {:?}",
            correlation.duration_ms
        );
    }

    #[test]
    fn duplicate_span_ids_do_not_double_count_kinds_or_starts() {
        let first = span("tool.call", "dup", "0000000000000000", 1, 2);
        let second = span("tool.call", "dup", "0000000000000000", 5, 9);
        let other = span("llm.call", "solo", "0000000000000000", 3, 4);
        let correlation = correlate_spans(&[first, second, other]);
        assert_eq!(correlation.span_count, 2);
        assert_eq!(
            correlation.span_kinds,
            vec![("llm.call".to_string(), 1), ("tool.call".to_string(), 1),]
        );
    }
}
