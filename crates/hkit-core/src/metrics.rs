//! Pure metric aggregation over one run's OTLP spans.
//!
//! Consumes the flat span maps from [`crate::otel::parse_otlp_jsonl`] and
//! produces the WS2 metric set: tool/hook/LLM counters, token usage, derived
//! ratios, `llm.call` latency percentiles, and the ptop resource profile.

use crate::otel::{attr, attr_i64};
use serde_json::{json, Value};

/// Peak RSS (GB) allowed by the single-slot GPU policy.
pub const SINGLE_SLOT_MAX_RSS_GB: f64 = 26.0;

/// Aggregated metrics for one run.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct RunMetrics {
    pub tool_calls_total: i64,
    pub tool_calls_failed: i64,
    pub hook_denies: i64,
    pub hook_allows: i64,
    pub llm_calls: i64,
    pub tokens_input: i64,
    pub tokens_output: i64,
    pub cost_cents: i64,
    pub latency_p50_ms: f64,
    pub latency_p95_ms: f64,
    pub gpu_peak_gb: f64,
    pub cpu_avg_percent: f64,
    pub memory_peak_gb: f64,
    /// Spans with `status.code == 1` (OK) over total spans.
    pub success_rate: f64,
}

impl RunMetrics {
    /// Aggregate the metric fields from a run's spans. `cost_cents` is supplied
    /// by the caller (billing is out of band for OTLP traces).
    pub fn from_spans(spans: &[Value], cost_cents: i64) -> Self {
        let mut metrics = Self {
            cost_cents,
            ..Self::default()
        };
        let mut latencies: Vec<f64> = Vec::new();
        let mut resource_rows: Vec<&Value> = Vec::new();
        let mut spans_ok = 0i64;

        for span in spans {
            if span
                .get("status")
                .and_then(|s| s.get("code"))
                .and_then(Value::as_i64)
                .unwrap_or(0)
                == 1
            {
                spans_ok += 1;
            }
            match span.get("name").and_then(Value::as_str).unwrap_or("") {
                "tool.call" => {
                    metrics.tool_calls_total += 1;
                    if attr(span, "hkit.error").is_some() {
                        metrics.tool_calls_failed += 1;
                    }
                }
                "llm.call" => {
                    metrics.llm_calls += 1;
                    metrics.tokens_input += attr_i64(span, "gen_ai.usage.input_tokens");
                    metrics.tokens_output += attr_i64(span, "gen_ai.usage.output_tokens");
                    if let Some(duration) = span_duration_ms(span) {
                        latencies.push(duration);
                    }
                }
                "resource.profile" => resource_rows.push(span),
                _ => {}
            }
            for event in span
                .get("events")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if matches!(
                    event.get("name").and_then(Value::as_str),
                    Some("hook.pre") | Some("hook.post")
                ) {
                    let Some(decision) = event
                        .get("attributes")
                        .and_then(Value::as_array)
                        .and_then(|attrs| {
                            attrs.iter().find(|kv| {
                                kv.get("key").and_then(Value::as_str) == Some("hkit.decision")
                            })
                        })
                        .and_then(|kv| kv.get("value"))
                        .and_then(|v| v.get("stringValue"))
                        .and_then(Value::as_str)
                    else {
                        continue;
                    };
                    if decision == "deny" {
                        metrics.hook_denies += 1;
                    } else {
                        metrics.hook_allows += 1;
                    }
                }
            }
        }

        let total = spans.len();
        metrics.success_rate = if total == 0 {
            0.0
        } else {
            spans_ok as f64 / total as f64
        };
        metrics.latency_p50_ms = percentile(&mut latencies, 0.50);
        metrics.latency_p95_ms = percentile(&mut latencies, 0.95);
        metrics.cpu_avg_percent = average(
            resource_rows
                .iter()
                .map(|s| attr_i64(s, "cpu.utilization_percent") as f64),
        );
        metrics.memory_peak_gb = resource_rows
            .iter()
            .map(|s| attr_i64(s, "memory.rss_gb") as f64)
            .fold(0.0_f64, f64::max);
        metrics.gpu_peak_gb = resource_rows
            .iter()
            .map(|s| attr_i64(s, "gpu.vram_gb") as f64)
            .fold(0.0_f64, f64::max);
        metrics
    }

    /// `spans_ok / total` (already computed) exposed as `success_rate`.
    pub fn success_rate(&self) -> f64 {
        self.success_rate
    }

    /// `hook_denies / (hook_denies + hook_allows)`; 0 when no hook events.
    pub fn deny_rate(&self) -> f64 {
        let total = self.hook_denies + self.hook_allows;
        if total == 0 {
            0.0
        } else {
            self.hook_denies as f64 / total as f64
        }
    }

    /// `tokens_output / (tool_calls_total + 1)` — tokens per executed step.
    pub fn token_efficiency(&self) -> f64 {
        let steps = self.tool_calls_total + 1;
        self.tokens_output as f64 / steps as f64
    }

    /// Serialize to the verdict's `metrics` object (spec field names).
    pub fn to_json(&self) -> Value {
        json!({
            "success_rate": self.success_rate,
            "tool_calls_total": self.tool_calls_total,
            "tool_calls_failed": self.tool_calls_failed,
            "hook_denies": self.hook_denies,
            "hook_allows": self.hook_allows,
            "llm_calls": self.llm_calls,
            "tokens_input": self.tokens_input,
            "tokens_output": self.tokens_output,
            "cost_cents": self.cost_cents,
            "cost_per_task": self.cost_cents,
            "latency_p50_ms": self.latency_p50_ms,
            "latency_p95_ms": self.latency_p95_ms,
            "gpu_peak_gb": self.gpu_peak_gb,
            "cpu_avg_percent": self.cpu_avg_percent,
            "memory_peak_gb": self.memory_peak_gb,
            "deny_rate": self.deny_rate(),
            "token_efficiency": self.token_efficiency(),
        })
    }
}

/// Resource profile summary from `resource.profile` spans (ptop samples).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ResourceProfile {
    pub samples: usize,
    pub cpu_utilization_percent: f64,
    pub memory_rss_gb: f64,
    pub gpu_vram_gb: f64,
    pub heap_allocations_per_sec: f64,
}

impl ResourceProfile {
    /// Single-slot policy: one local model slot and RSS below the cap.
    pub fn single_slot_valid(&self) -> bool {
        self.samples > 0 && self.memory_rss_gb < SINGLE_SLOT_MAX_RSS_GB
    }

    /// Serialize to the verdict's `resource_profile` object.
    pub fn to_json(&self) -> Value {
        json!({
            "samples": self.samples,
            "cpu_utilization_percent": self.cpu_utilization_percent,
            "memory_rss_gb": self.memory_rss_gb,
            "gpu_vram_gb": self.gpu_vram_gb,
            "heap_allocations_per_sec": self.heap_allocations_per_sec,
            "single_slot_valid": self.single_slot_valid(),
        })
    }
}

/// Summarize `resource.profile` spans; `None` when the run has no samples.
pub fn resource_profile(spans: &[Value]) -> Option<ResourceProfile> {
    let profiles: Vec<&Value> = spans
        .iter()
        .filter(|span| span.get("name").and_then(Value::as_str) == Some("resource.profile"))
        .collect();
    if profiles.is_empty() {
        return None;
    }
    Some(ResourceProfile {
        samples: profiles.len(),
        cpu_utilization_percent: average(
            profiles
                .iter()
                .map(|s| attr_i64(s, "cpu.utilization_percent") as f64),
        ),
        memory_rss_gb: profiles
            .iter()
            .map(|s| attr_i64(s, "memory.rss_gb") as f64)
            .fold(0.0_f64, f64::max),
        gpu_vram_gb: profiles
            .iter()
            .map(|s| attr_i64(s, "gpu.vram_gb") as f64)
            .fold(0.0_f64, f64::max),
        heap_allocations_per_sec: average(
            profiles
                .iter()
                .map(|s| attr_i64(s, "heap.allocations_per_sec") as f64),
        ),
    })
}

/// Span duration in milliseconds from OTLP nanosecond timestamps.
pub fn span_duration_ms(span: &Value) -> Option<f64> {
    let start: u128 = span.get("startTimeUnixNano")?.as_str()?.parse().ok()?;
    let end: u128 = span.get("endTimeUnixNano")?.as_str()?.parse().ok()?;
    Some(end.saturating_sub(start) as f64 / 1_000_000.0)
}

/// Nearest-rank percentile of a sample set; 0.0 when empty.
pub fn percentile(values: &mut [f64], q: f64) -> f64 {
    if values.is_empty() {
        return 0.0;
    }
    values.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let index = ((values.len() as f64 - 1.0) * q).round() as usize;
    values[index.min(values.len() - 1)]
}

fn average(values: impl Iterator<Item = f64>) -> f64 {
    let (sum, count) = values.fold((0.0_f64, 0_u64), |(sum, count), v| (sum + v, count + 1));
    if count == 0 {
        0.0
    } else {
        sum / count as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn llm_span(start_ns: u128, end_ns: u128, tokens_in: i64, tokens_out: i64) -> Value {
        json!({
            "name": "llm.call",
            "startTimeUnixNano": start_ns.to_string(),
            "endTimeUnixNano": end_ns.to_string(),
            "attributes": [
                {"key": "gen_ai.usage.input_tokens", "value": {"intValue": tokens_in.to_string()}},
                {"key": "gen_ai.usage.output_tokens", "value": {"intValue": tokens_out.to_string()}},
            ],
            "events": [],
        })
    }

    fn profile_span(cpu: f64, rss: f64, vram: f64) -> Value {
        json!({
            "name": "resource.profile",
            "startTimeUnixNano": "1", "endTimeUnixNano": "2",
            "attributes": [
                {"key": "cpu.utilization_percent", "value": {"intValue": cpu.to_string()}},
                {"key": "memory.rss_gb", "value": {"intValue": rss.to_string()}},
                {"key": "gpu.vram_gb", "value": {"intValue": vram.to_string()}},
                {"key": "heap.allocations_per_sec", "value": {"intValue": "100"}},
            ],
            "events": [],
        })
    }

    #[test]
    fn metrics_count_tools_tokens_and_latencies() -> Result<(), String> {
        let spans = vec![
            llm_span(1_000_000_000, 2_000_000_000, 100, 40),
            llm_span(3_000_000_000, 3_500_000_000, 50, 20),
            json!({"name": "tool.call", "events": [], "startTimeUnixNano": "1", "endTimeUnixNano": "2"}),
            json!({
                "name": "tool.call", "startTimeUnixNano": "1", "endTimeUnixNano": "2",
                "attributes": [{"key": "hkit.error", "value": {"stringValue": "boom"}}],
                "events": [],
            }),
        ];
        let mut with_status: Vec<Value> = spans;
        for span in &mut with_status {
            span["status"] = json!({"code": 1});
        }
        let metrics = RunMetrics::from_spans(&with_status, 0);
        assert_eq!(metrics.tool_calls_total, 2);
        assert_eq!(metrics.tool_calls_failed, 1);
        assert_eq!(metrics.llm_calls, 2);
        assert_eq!(metrics.tokens_input, 150);
        assert_eq!(metrics.tokens_output, 60);
        // Latencies: 1000ms and 500ms; nearest-rank p50 picks the upper middle.
        assert!((metrics.latency_p50_ms - 1000.0).abs() < 0.001);
        assert!((metrics.latency_p95_ms - 1000.0).abs() < 0.001);
        assert!((metrics.success_rate - 1.0).abs() < 1e-9);
        assert!(
            (metrics.token_efficiency() - 20.0).abs() < 0.001,
            "60/(2+1)"
        );
        assert!((metrics.deny_rate() - 0.0).abs() < 1e-9);
        Ok(())
    }

    #[test]
    fn metrics_count_hook_events_and_status() -> Result<(), String> {
        let deny = json!([{"name": "hook.pre", "attributes": [
            {"key": "hkit.decision", "value": {"stringValue": "deny"}}]}]);
        let allow = json!([
            {"name": "hook.pre", "attributes": [{"key": "hkit.decision", "value": {"stringValue": "allow"}}]},
            {"name": "hook.post", "attributes": [{"key": "hkit.circuit_breaker", "value": {"stringValue": "reset"}}]}
        ]);
        let spans = vec![
            json!({"name": "tool.call", "events": deny, "startTimeUnixNano": "1", "endTimeUnixNano": "2", "status": {"code": 1}}),
            json!({"name": "tool.call", "events": allow, "startTimeUnixNano": "1", "endTimeUnixNano": "2", "status": {"code": 1}}),
            json!({"name": "tool.call", "events": [], "startTimeUnixNano": "1", "endTimeUnixNano": "2", "status": {"code": 2}}),
        ];
        let metrics = RunMetrics::from_spans(&spans, 0);
        assert_eq!(metrics.hook_denies, 1);
        assert_eq!(metrics.hook_allows, 1);
        assert!((metrics.deny_rate() - 0.5).abs() < 1e-9);
        assert!((metrics.success_rate - (2.0 / 3.0)).abs() < 1e-9);
        Ok(())
    }

    #[test]
    fn resource_profile_aggregates_ptop_samples() -> Result<(), String> {
        let spans = vec![profile_span(40.0, 20.0, 0.0), profile_span(50.0, 24.0, 4.0)];
        let profile = resource_profile(&spans).ok_or_else(|| "profile missing".to_string())?;
        assert_eq!(profile.samples, 2);
        assert!((profile.cpu_utilization_percent - 45.0).abs() < 0.001);
        assert!((profile.memory_rss_gb - 24.0).abs() < 0.001);
        assert!((profile.gpu_vram_gb - 4.0).abs() < 0.001);
        assert!(profile.single_slot_valid());
        let over = resource_profile(&[profile_span(40.0, 30.0, 0.0)])
            .ok_or_else(|| "over profile missing".to_string())?;
        assert!(!over.single_slot_valid(), "RSS above the single-slot cap");
        assert!(resource_profile(&[]).is_none());
        Ok(())
    }

    #[test]
    fn metrics_json_matches_spec_field_names() -> Result<(), String> {
        let metrics = RunMetrics::from_spans(&[llm_span(1, 2, 10, 5)], 25);
        let json = metrics.to_json();
        assert_eq!(json["tokens_input"], 10);
        assert_eq!(json["tokens_output"], 5);
        assert_eq!(json["cost_cents"], 25);
        assert_eq!(json["llm_calls"], 1);
        assert_eq!(json["deny_rate"], 0.0);
        // No tool calls: tokens_output / (0 + 1) = 5.0.
        assert_eq!(json["token_efficiency"], 5.0);
        Ok(())
    }
}
