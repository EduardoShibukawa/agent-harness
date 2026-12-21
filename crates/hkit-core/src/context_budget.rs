//! Sans-IO context-budget config, transcript usage parser, and advisory.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Configured context window and the fractions at which an advisory fires.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContextBudget {
    pub tokens: u64,
    pub warn_at: Vec<f64>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub windows: BTreeMap<String, u64>,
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
    if b.windows.len() > 64 {
        return Err("windows must have at most 64 entries".to_string());
    }
    let mut seen: Vec<String> = Vec::with_capacity(b.windows.len());
    for (key, &value) in &b.windows {
        if !(1..=128).contains(&key.chars().count()) {
            return Err(format!("windows key {key:?} must be 1..=128 chars"));
        }
        if !(1000..=10_000_000).contains(&value) {
            return Err(format!("windows[{key:?}] must be in 1000..=10000000"));
        }
        let lowered = key.to_ascii_lowercase();
        if seen.contains(&lowered) {
            return Err(format!("windows keys collide ignoring ASCII case: {key:?}"));
        }
        seen.push(lowered);
    }
    Ok(())
}

/// Context window table for hosts that report no window of their own.
const BUILTIN_WINDOWS: &[(&str, u64)] = &[
    // https://platform.claude.com/docs/en/about-claude/models/overview, fetched 2026-11-27
    ("claude-fable-5-2", 1_000_000),
    ("claude-opus-5-5", 1_000_000),
    ("claude-sonnet-5-5", 1_000_000),
    ("claude-haiku-5-5", 1_000_000),
    // https://aistudio.google.com/docs/models/gemini-4-hydrogen , .../gemini-4-neon , .../gemini-4-argon , fetched 2026-11-27
    ("gemini-4-hydrogen", 1_048_576),
    ("gemini-4-neon", 1_048_576),
    ("gemini-4-argon", 1_048_576),
];

/// Tokens and reporting model of the last qualifying transcript line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextUsage {
    pub tokens: u64,
    pub model: Option<String>,
}

/// Common guard for a Claude assistant line carrying a usage object.
/// Returns the `message` object when the line qualifies (assistant, not sidechain,
/// not API error, not synthetic, with an object `usage`); `None` otherwise.
pub fn qualifying_assistant_message(value: &Value) -> Option<&Value> {
    if value.get("type").and_then(Value::as_str) != Some("assistant") {
        return None;
    }
    if value.get("isSidechain").and_then(Value::as_bool) == Some(true)
        || value.get("isApiErrorMessage").and_then(Value::as_bool) == Some(true)
    {
        return None;
    }
    let message = value.get("message")?;
    if message.get("model").and_then(Value::as_str) == Some("<synthetic>") {
        return None;
    }
    let usage = message.get("usage")?;
    if !usage.is_object() {
        return None;
    }
    Some(message)
}

/// Sum the usage counters of the last qualifying line in a transcript tail:
/// a Claude assistant line's three counters, or an Antigravity
/// `PLANNER_RESPONSE` line's u64 `input_tokens + cache_read_tokens` (a missing
/// cache counter is 0). Unparsable and non-qualifying lines are skipped.
pub fn latest_context_usage(tail: &str) -> Option<ContextUsage> {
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
                return Some(ContextUsage {
                    tokens: total,
                    model: model_of(&value, "model"),
                });
            }
            continue;
        }
        let Some(message) = qualifying_assistant_message(&value) else {
            continue;
        };
        let Some(usage) = message.get("usage") else {
            continue;
        };
        let counter = |key: &str| -> u64 { usage.get(key).and_then(Value::as_u64).unwrap_or(0) };
        let total = counter("input_tokens")
            .saturating_add(counter("cache_read_input_tokens"))
            .saturating_add(counter("cache_creation_input_tokens"));
        if total > 0 {
            return Some(ContextUsage {
                tokens: total,
                model: model_of(message, "model"),
            });
        }
    }
    None
}

fn model_of(value: &Value, key: &str) -> Option<String> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|m| !m.is_empty())
        .map(str::to_string)
}

/// The window entry matching a model: full model, text after the last `/`, or
/// the longest key that prefixes that text up to a `-`, `:`, `@` or `[`.
fn match_key<'a, I: Iterator<Item = (&'a str, u64)>>(
    entries: I,
    model: &str,
) -> Option<(&'a str, u64)> {
    let entries: Vec<(&str, u64)> = entries.collect();
    if let Some(&hit) = entries
        .iter()
        .find(|(key, _)| model.eq_ignore_ascii_case(key))
    {
        return Some(hit);
    }
    let tail = model.rsplit('/').next().unwrap_or(model);
    if let Some(&hit) = entries
        .iter()
        .find(|(key, _)| tail.eq_ignore_ascii_case(key))
    {
        return Some(hit);
    }
    entries
        .into_iter()
        .filter(|(key, _)| {
            tail.get(..key.len())
                .is_some_and(|prefix| prefix.eq_ignore_ascii_case(key))
                && tail
                    .get(key.len()..)
                    .and_then(|rest| rest.chars().next())
                    .is_some_and(|delimiter| matches!(delimiter, '-' | ':' | '@' | '['))
        })
        .max_by_key(|(key, _)| key.len())
}

/// Resolve the advisory window: reported, then `windows`, then built-in, then
/// the configured `tokens`. The label names the source for steps 1-3.
fn window_for(
    budget: &ContextBudget,
    model: Option<&str>,
    reported: Option<u64>,
) -> (u64, Option<String>) {
    if let Some(window) = reported {
        let label = model
            .map(str::trim)
            .filter(|m| !m.is_empty())
            .unwrap_or("the session model");
        return (window, Some(label.to_string()));
    }
    let Some(model) = model else {
        return (budget.tokens, None);
    };
    let configured = match_key(budget.windows.iter().map(|(k, v)| (k.as_str(), *v)), model);
    configured
        .or_else(|| match_key(BUILTIN_WINDOWS.iter().copied(), model))
        .map_or((budget.tokens, None), |(key, window)| {
            (window, Some(key.to_string()))
        })
}

/// Advisory for a newly crossed threshold, or `None` when already warned.
/// When `continue_with` is `Some((agent, model))`, the final sentence names the
/// exact Orca command to continue with the same agent and model.
pub fn advise(
    budget: &ContextBudget,
    used: u64,
    model: Option<&str>,
    reported_window: Option<u64>,
    warned: u8,
    continue_with: Option<(&str, &str)>,
) -> Option<(u8, String)> {
    let (window, label) = window_for(budget, model, reported_window);
    // Capped base: min(window, budget.tokens). This amends SPEC-H19.
    let base = window.min(budget.tokens);
    let level = budget
        .warn_at
        .iter()
        .filter(|&&f| used as f64 >= f * base as f64)
        .count() as u8;
    if level <= warned {
        return None;
    }
    let pct = used.saturating_mul(100) / base.max(1);
    // Head builder: show_label=true includes " for {label}", false omits it.
    // When tokens binds (budget.tokens < window), show the capped wording.
    let tokens_binds = budget.tokens < window;
    let head = |show_label: bool| {
        match (&label, show_label, tokens_binds) {
        (Some(l), true, false) => format!(
            "[hkit] context-budget: ~{used} tokens in context ({pct}% of {window} for {l}). "
        ),
        (Some(l), true, true) => format!(
            "[hkit] context-budget: ~{used} tokens in context ({pct}% of {} budget; window {window} for {l}). ",
            budget.tokens
        ),
        (_, false, true) => format!(
            "[hkit] context-budget: ~{used} tokens in context ({pct}% of {} budget; window {window}). ",
            budget.tokens
        ),
        _ => format!("[hkit] context-budget: ~{used} tokens in context ({pct}% of {window}). "),
    }
    };
    // Overdue prefix: only when warn_at has more than one entry and this is the last level.
    let overdue = budget.warn_at.len() > 1 && level as usize == budget.warn_at.len();
    let overdue_prefix = if overdue { "Overdue: " } else { "" };
    let legacy = format!(
        "{}{}Write .storage/handoff/HANDOFF.md and continue in a new session.",
        overdue_prefix,
        head(true)
    );
    let text = match continue_with {
        Some((agent, model_name)) => {
            let c = format!(
                "{}{}Write .storage/handoff/HANDOFF.md, then continue with the SAME agent and model: orca agent launch --agent {agent} --model {model_name} --prompt \"Read .storage/handoff/HANDOFF.md and continue.\" Do not switch agent or model.",
                overdue_prefix,
                head(label.as_deref() != Some(model_name))
            );
            if c.len() <= 400 {
                c
            } else {
                legacy
            }
        }
        None => legacy,
    };
    Some((level, text))
}

/// Literal rule id for a warn_at level, required by feature_catalog_tests.rs phantom-id scan.
pub fn rule_id_for_level(level: u8) -> &'static str {
    match level {
        1 => "HG-CONTEXT-BUDGET-1",
        2 => "HG-CONTEXT-BUDGET-2",
        _ => "HG-CONTEXT-BUDGET",
    }
}

#[cfg(test)]
#[path = "context_budget_tests.rs"]
mod context_budget_tests;
