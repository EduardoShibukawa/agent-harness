//! Best-effort `llm.call` spans derived from a Claude transcript (SPEC-H27 AC-1..AC-4).

use hkit_core::llm_calls::parse_llm_calls;
use hkit_core::otel::{key_values_to_json, llm_call_attributes};
use serde_json::Value;
use std::fs;
use std::path::Path;

const MAX_TAIL_BYTES: usize = 64 * 1024;
const SEEN_FILE: &str = ".storage/harness/claude_llm_seen.json";

fn compute_cost_usd(root: &Path, model: &str, input_tokens: i64, output_tokens: i64) -> f64 {
    // Read pricing from data-ml/model_pricing.json
    let pricing_path = root.join("data-ml").join("model_pricing.json");
    let raw = match std::fs::read_to_string(&pricing_path) {
        Ok(r) => r,
        Err(_) => return 0.0,
    };
    let parsed: serde_json::Value = match serde_json::from_str(&raw) {
        Ok(v) => v,
        Err(_) => return 0.0,
    };
    let models = match parsed.get("models").and_then(|m| m.as_object()) {
        Some(m) => m,
        None => return 0.0,
    };
    // Map Claude model name (e.g. "claude-sonnet-4-5-20250929") to pricing key
    let pricing_key = if model.starts_with("anthropic/") {
        model.to_string()
    } else {
        // strip trailing date suffix
        let base = model
            .rsplit_once('-')
            .map(|(b, suffix)| {
                if suffix.chars().all(|c| c.is_ascii_digit()) {
                    b
                } else {
                    model
                }
            })
            .unwrap_or(model);
        format!("anthropic/{}", base)
    };
    let p = match models.get(&pricing_key) {
        Some(p) => p,
        None => return 0.0,
    };
    let input_per_1m = p
        .get("input_per_1m")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    let output_per_1m = p
        .get("output_per_1m")
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    (input_tokens as f64) * input_per_1m / 1_000_000.0
        + (output_tokens as f64) * output_per_1m / 1_000_000.0
}

pub(crate) fn emit(root: &Path, payload: Option<&Value>) {
    let Some(path) = sink_path() else {
        return;
    };
    let Some(norm) = payload.map(hkit_core::normalize_hook_payload) else {
        return;
    };
    let Some(transcript) = norm.transcript_path.as_deref() else {
        return;
    };
    let transcript = std::path::Path::new(transcript);
    if !transcript.is_file() {
        return;
    }
    let tail = read_tail(transcript);
    let calls = parse_llm_calls(&tail);
    if calls.is_empty() {
        return;
    }
    let seen_path = root.join(SEEN_FILE);
    let mut seen = load_seen(&seen_path);
    for call in calls {
        let key = match call.response_id.clone() {
            Some(id) if !id.is_empty() => id,
            _ => continue,
        };
        if seen.contains(&key) {
            continue;
        }
        let cost = compute_cost_usd(root, &call.model, call.input_tokens, call.output_tokens);
        let mut attrs = llm_call_attributes(
            "anthropic",
            &call.model,
            call.input_tokens,
            call.output_tokens,
            call.finish_reason.as_deref().unwrap_or(""),
            cost,
        );
        if call.finish_reason.is_none() {
            attrs.retain(|kv| kv.key.as_str() != "gen_ai.response.finish_reason");
        }
        let attr_json = key_values_to_json(&attrs);
        let start = call.start_unix_nanos.unwrap_or(0);
        let end = call.end_unix_nanos.unwrap_or(start);
        let span = serde_json::json!({
            "resourceSpans": [{
                "resource": {"attributes": [{"key":"service.name","value":{"stringValue":"hkit-cli"}}]},
                "scopeSpans": [{
                    "scope": {"name":"hkit-cli","version":"0.1.0"},
                    "spans": [{
                        "name": "llm.call",
                        "traceId": "00000000000000000000000000000000",
                        "spanId": format!("{:016x}", u64::from_be_bytes(blake3::hash(key.as_bytes()).as_bytes()[..8].try_into().unwrap_or([0;8]))),
                        "startTimeUnixNano": start.to_string(),
                        "endTimeUnixNano": end.to_string(),
                        "attributes": attr_json,
                        "status": {"code": 0}
                    }]
                }]
            }]
        });
        if let Ok(line) = serde_json::to_string(&span) {
            let _ = crate::util::append_line(&path, &line);
        }
        seen.insert(key);
    }
    save_seen(&seen_path, &seen);
}

fn sink_path() -> Option<std::path::PathBuf> {
    std::env::var("HKIT_OTEL_JSONL")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .map(std::path::PathBuf::from)
}

fn read_tail(path: &Path) -> String {
    let Ok(bytes) = fs::read(path) else {
        return String::new();
    };
    let size = bytes.len();
    let start = size.saturating_sub(MAX_TAIL_BYTES);
    String::from_utf8_lossy(&bytes[start..]).to_string()
}

fn load_seen(path: &Path) -> std::collections::BTreeSet<String> {
    fs::read_to_string(path)
        .ok()
        .and_then(|raw| serde_json::from_str::<Vec<String>>(&raw).ok())
        .map(|v| v.into_iter().collect())
        .unwrap_or_default()
}

fn save_seen(path: &Path, seen: &std::collections::BTreeSet<String>) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let vec: Vec<&String> = seen.iter().collect();
    if let Ok(json) = serde_json::to_string(&vec) {
        let _ = fs::write(path, json);
    }
}

#[cfg(test)]
#[path = "claude_llm_tests.rs"]
mod tests;
