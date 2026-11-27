//! Sans-IO context-budget config, transcript usage parser, and advisory.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Configured context window and the fractions at which an advisory fires.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContextBudget {
    pub tokens: u64,
    pub warn_at: Vec<f64>,
}

/// Fail-closed semantic validation of a configured context budget.
pub fn validate(b: &ContextBudget) -> Result<(), String> {
    if !(1000..=10_000_000).contains(&b.tokens) {
        return Err("tokens must be in 1000..=10000000".to_string());
    }
    if !(1..=5).contains(&b.warn_at.len()) {
        return Err("warn_at must have 1..=5 entries".to_string());
    }
    let mut previous = 0.0;
    for (i, &f) in b.warn_at.iter().enumerate() {
        if !f.is_finite() || f <= 0.0 || f > 1.0 {
            return Err(format!("warn_at[{i}] must be finite and in (0, 1]"));
        }
        if f <= previous {
            return Err("warn_at must be strictly increasing".to_string());
        }
        previous = f;
    }
    Ok(())
}

/// Sum the usage counters of the last qualifying line in a transcript tail:
/// a Claude assistant line's three counters, or an Antigravity
/// `PLANNER_RESPONSE` line's u64 `input_tokens + cache_read_tokens` (a missing
/// cache counter is 0). Unparsable and non-qualifying lines are skipped.
pub fn latest_context_tokens(tail: &str) -> Option<u64> {
    for line in tail.lines().rev() {
        let Ok(value) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        if value.get("type").and_then(Value::as_str) == Some("PLANNER_RESPONSE") {
            let Some(input) = value.get("input_tokens").and_then(Value::as_u64) else {
                continue;
            };
            let cache_read = value
                .get("cache_read_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0);
            let total = input.saturating_add(cache_read);
            if total > 0 {
                return Some(total);
            }
            continue;
        }
        if value.get("type").and_then(Value::as_str) != Some("assistant") {
            continue;
        }
        if value.get("isSidechain").and_then(Value::as_bool) == Some(true)
            || value.get("isApiErrorMessage").and_then(Value::as_bool) == Some(true)
        {
            continue;
        }
        let Some(message) = value.get("message") else {
            continue;
        };
        if message.get("model").and_then(Value::as_str) == Some("<synthetic>") {
            continue;
        }
        let Some(usage) = message.get("usage") else {
            continue;
        };
        if !usage.is_object() {
            continue;
        }
        let counter = |key: &str| -> u64 { usage.get(key).and_then(Value::as_u64).unwrap_or(0) };
        let total = counter("input_tokens")
            .saturating_add(counter("cache_read_input_tokens"))
            .saturating_add(counter("cache_creation_input_tokens"));
        if total > 0 {
            return Some(total);
        }
    }
    None
}

/// Advisory for a newly crossed threshold, or `None` when already warned.
pub fn advise(budget: &ContextBudget, used: u64, warned: u8) -> Option<(u8, String)> {
    let level = budget
        .warn_at
        .iter()
        .filter(|&&f| used as f64 >= f * budget.tokens as f64)
        .count() as u8;
    if level <= warned {
        return None;
    }
    let pct = used.saturating_mul(100) / budget.tokens.max(1);
    let text = format!(
        "[hkit] context-budget: ~{used} tokens in context ({pct}% of {}). Write .storage/handoff/HANDOFF.md and continue in a new session.",
        budget.tokens
    );
    Some((level, text))
}

#[cfg(test)]
#[path = "context_budget_tests.rs"]
mod context_budget_tests;
