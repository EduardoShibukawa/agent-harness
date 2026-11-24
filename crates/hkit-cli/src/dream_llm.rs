//! Cliente OpenCode e parser JSONL para papéis do Dream Loop (`hkit orchestrate --bot`).

use hkit_core::{parse_harness_config, ModelPool};
use serde_json::Value;
use std::fs;
use std::path::Path;
use std::process::Command;

pub(crate) const DEFAULT_MODEL: &str = "cent-ai/hy4-flash-free";

#[derive(Debug, Clone)]
pub(crate) struct LlmOutput {
    pub text: String,
    pub tokens: u64,
    pub cost_usd: f64,
}

pub(crate) fn harness_model(repo: &Path, pool: &str) -> Option<String> {
    let raw = fs::read_to_string(repo.join("harness.yaml")).ok()?;
    let config = parse_harness_config(&raw).ok()?;
    let parsed: ModelPool = serde_json::from_value(Value::String(pool.to_string())).ok()?;
    config
        .routing_overrides
        .pool_models
        .for_pool(parsed)
        .map(str::to_string)
}

pub(crate) fn resolve_model(repo: &Path, pool: &str) -> String {
    if let Ok(model) = std::env::var("HKIT_DREAM_MODEL") {
        if !model.trim().is_empty() {
            return model;
        }
    }
    harness_model(repo, pool).unwrap_or_else(|| DEFAULT_MODEL.to_string())
}

pub(crate) fn call_llm(
    repo: &Path,
    model: &str,
    role_name: &str,
    pool: &str,
    prompt_body: &str,
    context: &str,
) -> Result<LlmOutput, String> {
    let bin = std::env::var("HKIT_OPENCODE_BIN").unwrap_or_else(|_| "opencode".to_string());
    let prompt = if context.trim().is_empty() {
        format!("You are the {role_name} agent (pool {pool}).\n\n{prompt_body}")
    } else {
        format!(
            "You are the {role_name} agent (pool {pool}).\n\n{prompt_body}\n\n## Context\n\n{context}"
        )
    };
    let output = Command::new(&bin)
        .args([
            "run",
            "--model",
            model,
            "--format",
            "json",
            "--archived",
            "--auto",
        ])
        .arg(&prompt)
        .env("HKIT_NO_WRAP", "1")
        .env("ORCA_AGENT_SESSION_ID", "")
        .current_dir(repo)
        .output()
        .map_err(|e| format!("falha ao executar {bin}: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "{bin} run falhou: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let raw = String::from_utf8_lossy(&output.stdout);
    parse_opencode_jsonl(&raw)
}

pub(crate) fn parse_opencode_jsonl(raw: &str) -> Result<LlmOutput, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("resposta opencode vazia".to_string());
    }
    let mut texts = Vec::new();
    let mut tokens = 0u64;
    let mut cost_usd = 0.0;
    let mut parsed_lines = 0usize;

    for line in trimmed.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let Ok(val) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        parsed_lines += 1;
        let part_text = extract_event_text(&val);
        if !part_text.is_empty() {
            texts.push(part_text);
        }
        tokens += extract_tokens(&val);
        if let Some(cost) = find_number(&val, "cost") {
            cost_usd += cost;
        }
    }

    if parsed_lines == 0 {
        return Err(format!(
            "resposta opencode não é JSON/JSONL válido; stdout={trimmed}"
        ));
    }
    Ok(LlmOutput {
        text: texts.join("\n"),
        tokens,
        cost_usd,
    })
}

fn extract_event_text(value: &Value) -> String {
    let Some(map) = value.as_object() else {
        return json_text(value);
    };
    match map.get("type").and_then(Value::as_str) {
        Some("step_start" | "step_finish" | "reasoning" | "tool_use") => return String::new(),
        Some("text") => {
            if let Some(t) = map
                .get("part")
                .and_then(|p| p.get("text"))
                .and_then(Value::as_str)
            {
                return t.to_string();
            }
            if let Some(t) = map.get("text").and_then(Value::as_str) {
                return t.to_string();
            }
            return String::new();
        }
        _ => {}
    }
    if let Some(parts) = map.get("parts").and_then(Value::as_array) {
        let collected: Vec<&str> = parts
            .iter()
            .filter(|p| p.get("type").and_then(Value::as_str) != Some("reasoning"))
            .filter_map(|p| p.get("text").and_then(Value::as_str))
            .collect();
        if !collected.is_empty() {
            return collected.join("\n");
        }
    }
    json_text(value)
}

fn extract_tokens(value: &Value) -> u64 {
    if let Some(n) = find_number(value, "tokens") {
        return n.max(0.0) as u64;
    }
    let tokens_obj = value
        .get("tokens")
        .or_else(|| value.get("part").and_then(|p| p.get("tokens")));
    let Some(obj) = tokens_obj.and_then(Value::as_object) else {
        return 0;
    };
    if let Some(total) = obj.get("total").and_then(Value::as_u64) {
        return total;
    }
    let input = obj.get("input").and_then(Value::as_u64).unwrap_or(0);
    let output = obj.get("output").and_then(Value::as_u64).unwrap_or(0);
    input + output
}

fn json_text(value: &Value) -> String {
    match value {
        Value::Object(map) => {
            for key in ["text", "content", "output", "result"] {
                if let Some(text) = map.get(key).and_then(Value::as_str) {
                    return text.to_string();
                }
            }
            map.values().map(json_text).collect::<Vec<_>>().join("\n")
        }
        Value::Array(items) => items.iter().map(json_text).collect::<Vec<_>>().join("\n"),
        Value::String(text) => text.clone(),
        _ => String::new(),
    }
}

fn find_number(value: &Value, key: &str) -> Option<f64> {
    match value {
        Value::Object(map) => {
            if let Some(n) = map.get(key).and_then(Value::as_f64) {
                return Some(n);
            }
            map.values().find_map(|v| find_number(v, key))
        }
        Value::Array(items) => items.iter().find_map(|v| find_number(v, key)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_opencode_multiline_jsonl() -> Result<(), String> {
        let stream = concat!(
            "{\"type\":\"step_start\"}\n",
            "{\"type\":\"reasoning\",\"part\":{\"text\":\"thinking\"}}\n",
            "{\"type\":\"text\",\"part\":{\"text\":\"line one\"}}\n",
            "{\"type\":\"text\",\"part\":{\"text\":\"line two\"}}\n",
            "{\"type\":\"step_finish\",\"part\":{\"cost\":0.015,\"tokens\":{\"input\":10,\"output\":32}}}\n",
        );
        let out = parse_opencode_jsonl(stream)?;
        assert_eq!(out.text, "line one\nline two");
        assert_eq!(out.tokens, 42);
        assert!((out.cost_usd - 0.015).abs() < 1e-9);
        Ok(())
    }
}
