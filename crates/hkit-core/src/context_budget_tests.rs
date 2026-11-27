//! SPEC-H14 context-budget core tests: Sans-IO config, usage parser, advisory.

use crate::config::parse_harness_config;
use crate::context_budget::{advise, latest_context_tokens, validate, ContextBudget};

fn budget(tokens: u64, warn_at: &[f64]) -> ContextBudget {
    ContextBudget {
        tokens,
        warn_at: warn_at.to_vec(),
    }
}

// SPEC-H14:AC-1
#[test]
fn ac1_config_parses_valid_block_and_fails_closed_on_invalid() -> Result<(), String> {
    let base = "version: 1\nproject_name: ctx\n";
    let absent = parse_harness_config(base).map_err(|e| format!("config without block: {e}"))?;
    assert!(absent.context_budget.is_none(), "absent block => None");

    let raw = format!("{base}context_budget:\n  tokens: 300000\n  warn_at: [0.6, 0.8]\n");
    let parsed = parse_harness_config(&raw).map_err(|e| format!("valid block: {e}"))?;
    let b = parsed
        .context_budget
        .as_ref()
        .ok_or("valid block must set context_budget")?;
    assert!(b.tokens == 300000, "tokens must parse");
    assert!(
        b.warn_at.len() == 2 && b.warn_at[0] == 0.6 && b.warn_at[1] == 0.8,
        "warn_at must parse"
    );
    assert!(validate(b).is_ok(), "valid block must validate");

    for rejected in [
        "context_budget:\n  tokens: 999\n  warn_at: [0.6]\n",
        "context_budget:\n  tokens: 10000001\n  warn_at: [0.6]\n",
        "context_budget:\n  tokens: 300000\n  warn_at: []\n",
        "context_budget:\n  tokens: 300000\n  warn_at: [0.1, 0.2, 0.3, 0.4, 0.5, 0.6]\n",
        "context_budget:\n  tokens: 300000\n  warn_at: [0.0]\n",
        "context_budget:\n  tokens: 300000\n  warn_at: [1.5]\n",
        "context_budget:\n  tokens: 300000\n  warn_at: [.nan]\n",
        "context_budget:\n  tokens: 300000\n  warn_at: [0.8, 0.6]\n",
        "context_budget:\n  tokens: 300000\n  warn_at: [0.6, 0.6]\n",
        "context_budget:\n  tokens: 300000\n",
        "context_budget:\n  tokens: 300000\n  warn_at: [0.6]\n  extra: 1\n",
    ] {
        let doc = format!("{base}{rejected}");
        assert!(
            parse_harness_config(&doc).is_err(),
            "must fail closed: {doc}"
        );
    }
    Ok(())
}

// SPEC-H14:AC-2
#[test]
fn ac2_latest_context_tokens_skips_noise_and_sums_three_counters() -> Result<(), String> {
    let tail = concat!(
        "{\"type\":\"assistant\",\"message\":{\"usage\":{\"input\",\n",
        "{\"type\":\"assistant\",\"message\":{\"model\":\"claude-opus\",\"usage\":{\"input_tokens\":1000,\"cache_read_input_tokens\":400,\"cache_creation_input_tokens\":100}}}\n",
        "{\"type\":\"assistant\",\"message\":{\"model\":\"<synthetic>\",\"usage\":{\"input_tokens\":0,\"cache_read_input_tokens\":0,\"cache_creation_input_tokens\":0}}}\n",
        "{\"type\":\"assistant\",\"isSidechain\":true,\"message\":{\"model\":\"claude-opus\",\"usage\":{\"input_tokens\":999999}}}\n",
        "{\"type\":\"user\",\"message\":{\"role\":\"user\",\"content\":\"done\"}}\n",
    );
    let total = latest_context_tokens(tail).ok_or("expected a qualifying assistant line")?;
    assert!(total == 1500, "expected 1000+400+100, got {total}");

    let only_user = "{\"type\":\"user\",\"message\":{\"content\":\"a\"}}\n{\"type\":\"user\",\"message\":{\"content\":\"b\"}}\n";
    assert!(
        latest_context_tokens(only_user).is_none(),
        "no assistant line => None"
    );
    Ok(())
}

// SPEC-H14:AC-3
#[test]
fn ac3_advise_fires_once_per_threshold_and_formats_text() -> Result<(), String> {
    let b = budget(1000, &[0.5, 0.8]);
    assert!(
        advise(&b, 400, 0).is_none(),
        "below first threshold => None"
    );

    let (level, text) = advise(&b, 500, 0).ok_or("crossing 0.5 must advise")?;
    assert!(level == 1, "first crossing has level 1");
    assert!(
        text == "[hkit] context-budget: ~500 tokens in context (50% of 1000). Write .storage/handoff/HANDOFF.md and continue in a new session.",
        "unexpected advisory: {text}"
    );
    for piece in ["500", "50%", "1000", "HANDOFF.md"] {
        assert!(
            text.contains(piece),
            "advisory must contain {piece}: {text}"
        );
    }

    let (level2, text2) = advise(&b, 900, 1).ok_or("crossing 0.8 must advise")?;
    assert!(level2 == 2, "second crossing has level 2");
    assert!(text2.contains("90%"), "percent rounded down: {text2}");

    assert!(
        advise(&b, 900, 2).is_none(),
        "already warned at level 2 => None"
    );
    Ok(())
}

// SPEC-H16:AC-1
#[test]
fn ac1_latest_context_tokens_antigravity_shapes() -> Result<(), String> {
    let cases: &[(&str, Option<u64>)] = &[
        (
            "{\"type\":\"PLANNER_RESPONSE\",\"input_tokens\":2725,\"cache_read_tokens\":347666}\n",
            Some(350_391),
        ),
        (
            "{\"type\":\"PLANNER_RESPONSE\",\"input_tokens\":2725}\n",
            Some(2725),
        ),
        (
            concat!(
                "{\"type\":\"PLANNER_RESPONSE\",\"input_tokens\":2725,\"cache_read_tokens\":347666}\n",
                "{\"type\":\"PLANNER_RESPONSE\",\"input_tokens\":0,\"cache_read_tokens\":0}\n",
            ),
            Some(350_391),
        ),
        (
            concat!(
                "{\"type\":\"PLANNER_RESPONSE\",\"input_tokens\":2725,\"cache_read_tokens\":347666}\n",
                "{\"type\":\"PLANNER_RESPONSE\",\"cache_read_tokens\":500}\n",
            ),
            Some(350_391),
        ),
        (
            concat!(
                "{\"type\":\"PLANNER_RESPONSE\",\"input_tokens\":2725,\"cache_read_tokens\":347666}\n",
                "{\"type\":\"assistant\",\"message\":{\"model\":\"claude-opus\",\"usage\":{\"input_tokens\":1000,\"cache_read_input_tokens\":400,\"cache_creation_input_tokens\":100}}}\n",
            ),
            Some(1500),
        ),
        (
            "{\"type\":\"GENERIC\",\"input_tokens\":2725,\"cache_read_tokens\":347666}\n",
            None,
        ),
    ];
    for (tail, expected) in cases {
        assert_eq!(latest_context_tokens(tail), *expected, "tail: {tail}");
    }
    Ok(())
}

// SPEC-H16:AC-2
#[test]
fn ac2_normalize_hook_payload_agy_fields() -> Result<(), String> {
    use crate::NormalizedHookPayload;

    let snake = serde_json::json!({"transcript_path": "/tmp/agy-transcript.jsonl"});
    let camel = serde_json::json!({"transcriptPath": "/tmp/agy-transcript.jsonl"});
    for (value, field) in [(&snake, "transcript_path"), (&camel, "transcriptPath")] {
        let normalized: NormalizedHookPayload = crate::normalize_hook_payload(value);
        assert_eq!(
            normalized.transcript_path.as_deref(),
            Some("/tmp/agy-transcript.jsonl"),
            "{field} must fill transcript_path"
        );
    }

    let bad = [
        serde_json::json!(0),
        serde_json::json!(-1),
        serde_json::json!("5"),
    ];
    for raw in &bad {
        let value = serde_json::json!({"context_tokens": raw});
        let normalized = crate::normalize_hook_payload(&value);
        assert_eq!(normalized.context_tokens, None, "{raw} => None");
    }
    let value = serde_json::json!({"context_tokens": 120000});
    let normalized = crate::normalize_hook_payload(&value);
    assert_eq!(normalized.context_tokens, Some(120000));

    let snake = serde_json::json!({"hook_event_name": "PreInvocation"});
    let camel = serde_json::json!({"hookEventName": "PreInvocation"});
    for (value, field) in [(&snake, "hook_event_name"), (&camel, "hookEventName")] {
        let normalized = crate::normalize_hook_payload(value);
        assert_eq!(
            normalized.event,
            crate::HookPhaseEvent::PreInvocation,
            "{field}"
        );
        assert_eq!(normalized.event.as_str(), "pre_invocation");
    }
    Ok(())
}
