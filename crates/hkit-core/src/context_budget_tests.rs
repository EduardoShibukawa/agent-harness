//! SPEC-H14 context-budget core tests: Sans-IO config, usage parser, advisory.

use crate::config::parse_harness_config;
use crate::context_budget::{advise, latest_context_usage, validate, ContextBudget};

fn budget(tokens: u64, warn_at: &[f64]) -> ContextBudget {
    ContextBudget {
        tokens,
        warn_at: warn_at.to_vec(),
        windows: Default::default(),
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
    assert!(b.windows.is_empty(), "omitted windows => empty map");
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

// SPEC-H19:AC-2
#[test]
fn ac2_config_windows_accept_the_bounds_and_reject_every_invalid_case() -> Result<(), String> {
    let base = "version: 1\nproject_name: ctx\n";
    let block = "context_budget:\n  tokens: 300000\n  warn_at: [0.6]\n";
    let parsed = parse_harness_config(&format!(
        "{base}{block}  windows:\n    claude-opus-5-5: 200000\n    deepseek-v4.1-flash: 100000\n"
    ))
    .map_err(|e| format!("valid windows: {e}"))?;
    let b = parsed.context_budget.ok_or("windows block must parse")?;
    assert_eq!(b.windows.len(), 2);
    assert_eq!(b.windows.get("claude-opus-5-5"), Some(&200_000));
    assert_eq!(b.windows.get("deepseek-v4.1-flash"), Some(&100_000));

    let max_entries: String = (0..64).map(|i| format!("    k{i}: 1000\n")).collect();
    let long_key = "a".repeat(128);
    for accepted in [
        max_entries,
        format!("    {long_key}: 1000\n"),
        format!("    {long_key}: 10000000\n"),
    ] {
        let doc = format!("{base}{block}  windows:\n{accepted}");
        assert!(parse_harness_config(&doc).is_ok(), "must accept: {doc}");
    }

    let over_entries: String = (0..65).map(|i| format!("    k{i}: 1000\n")).collect();
    let over_key = "a".repeat(129);
    for rejected in [
        "    \"\": 1000\n".to_string(),
        format!("    {over_key}: 1000\n"),
        "    claude-opus-5-5: 999\n".to_string(),
        "    claude-opus-5-5: 10000001\n".to_string(),
        over_entries,
        "    claude-opus-5-5: 1000\n    Claude-Opus-5-5: 2000\n".to_string(),
    ] {
        let doc = format!("{base}{block}  windows:\n{rejected}");
        assert!(
            parse_harness_config(&doc).is_err(),
            "must fail closed: {doc}"
        );
    }
    Ok(())
}

// SPEC-H19:AC-2
#[test]
fn ac2_builtin_windows_are_the_seven_documented_entries_without_collisions() {
    assert_eq!(super::BUILTIN_WINDOWS.len(), 7);
    for (key, value) in super::BUILTIN_WINDOWS {
        assert!(
            (1..=128).contains(&key.chars().count()),
            "built-in key bounds: {key}"
        );
        assert!(
            (1000..=10_000_000).contains(value),
            "built-in value bounds: {key}"
        );
    }
    for (key, expected) in [
        ("claude-fable-5-2", 1_000_000),
        ("claude-opus-5-5", 1_000_000),
        ("claude-sonnet-5-5", 1_000_000),
        ("claude-haiku-5-5", 1_000_000),
        ("gemini-4-hydrogen", 1_048_576),
        ("gemini-4-neon", 1_048_576),
        ("gemini-4-argon", 1_048_576),
    ] {
        let mut found = None;
        for (builtin, value) in super::BUILTIN_WINDOWS {
            if *builtin == key {
                found = Some(*value);
            }
        }
        assert_eq!(found, Some(expected), "{key}");
    }
    for (a, _) in super::BUILTIN_WINDOWS {
        for (b, _) in super::BUILTIN_WINDOWS {
            if a != b {
                assert!(
                    !a.eq_ignore_ascii_case(b),
                    "built-in case collision: {a} vs {b}"
                );
            }
        }
    }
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
    let total = latest_context_usage(tail)
        .map(|u| u.tokens)
        .ok_or("expected a qualifying assistant line")?;
    assert!(total == 1500, "expected 1000+400+100, got {total}");

    let only_user = "{\"type\":\"user\",\"message\":{\"content\":\"a\"}}\n{\"type\":\"user\",\"message\":{\"content\":\"b\"}}\n";
    assert!(
        latest_context_usage(only_user).is_none(),
        "no assistant line => None"
    );
    Ok(())
}

// SPEC-H14:AC-3
#[test]
fn ac3_advise_fires_once_per_threshold_and_formats_text() -> Result<(), String> {
    let b = budget(1000, &[0.5, 0.8]);
    assert!(
        advise(&b, 400, None, None, 0, None).is_none(),
        "below first threshold => None"
    );

    let (level, text) = advise(&b, 500, None, None, 0, None).ok_or("crossing 0.5 must advise")?;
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

    let (level2, text2) = advise(&b, 900, None, None, 1, None).ok_or("crossing 0.8 must advise")?;
    assert!(level2 == 2, "second crossing has level 2");
    assert!(text2.contains("90%"), "percent rounded down: {text2}");

    assert!(
        advise(&b, 900, None, None, 2, None).is_none(),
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
        assert_eq!(
            latest_context_usage(tail).map(|u| u.tokens),
            *expected,
            "tail: {tail}"
        );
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

// SPEC-H19:AC-3
#[test]
fn ac3_latest_context_usage_returns_tokens_and_model() -> Result<(), String> {
    let claude = "{\"type\":\"assistant\",\"message\":{\"model\":\"claude-opus-5-5\",\"usage\":{\"input_tokens\":10}}}\n";
    let usage = latest_context_usage(claude).ok_or("claude line must qualify")?;
    assert_eq!(usage.tokens, 10);
    assert_eq!(usage.model.as_deref(), Some("claude-opus-5-5"));

    let agy =
        "{\"type\":\"PLANNER_RESPONSE\",\"model\":\"gemini-4-hydrogen-high\",\"input_tokens\":5}\n";
    let usage = latest_context_usage(agy).ok_or("agy line must qualify")?;
    assert_eq!(usage.tokens, 5);
    assert_eq!(usage.model.as_deref(), Some("gemini-4-hydrogen-high"));

    for line in [
        "{\"type\":\"assistant\",\"message\":{\"usage\":{\"input_tokens\":7}}}\n",
        "{\"type\":\"assistant\",\"message\":{\"model\":\"\",\"usage\":{\"input_tokens\":7}}}\n",
        "{\"type\":\"PLANNER_RESPONSE\",\"model\":3,\"input_tokens\":7}\n",
        "{\"type\":\"PLANNER_RESPONSE\",\"input_tokens\":7}\n",
    ] {
        let usage = latest_context_usage(line).ok_or_else(|| format!("must qualify: {line}"))?;
        assert!(usage.model.is_none(), "no usable model: {line}");
    }
    Ok(())
}

// SPEC-H19:AC-3
#[test]
fn ac3_window_for_resolves_reported_config_builtin_then_fallback() {
    let mut b = budget(300_000, &[0.5]);
    b.windows.insert("claude-opus-5-5".into(), 200_000);
    b.windows.insert("deepseek-v4.1-flash".into(), 100_000);
    b.windows.insert("cent-ai/deepseek".into(), 150_000);
    b.windows.insert("prov/foo".into(), 120_000);
    b.windows.insert("m".into(), 400_000);

    assert_eq!(
        super::window_for(&b, Some("claude-opus-5-5"), Some(12345)),
        (12345, Some("claude-opus-5-5".to_string()))
    );
    assert_eq!(
        super::window_for(&b, None, Some(12345)),
        (12345, Some("the session model".to_string()))
    );
    assert_eq!(
        super::window_for(&b, Some("   "), Some(12345)),
        (12345, Some("the session model".to_string()))
    );

    assert_eq!(
        super::window_for(&b, Some("CLAUDE-OPUS-5-5"), None),
        (200_000, Some("claude-opus-5-5".to_string())),
        "full exact match ignores ASCII case"
    );
    assert_eq!(
        super::window_for(&b, Some("prov/FOO"), None),
        (120_000, Some("prov/foo".to_string())),
        "key equals the text after the last slash"
    );
    assert_eq!(
        super::window_for(&b, Some("cent-ai/deepseek-v4.1-flash-free"), None),
        (100_000, Some("deepseek-v4.1-flash".to_string())),
        "longest delimited prefix after the last slash"
    );
    assert_eq!(
        super::window_for(&b, Some("cent-ai/deepseek"), None),
        (150_000, Some("cent-ai/deepseek".to_string())),
        "provider-prefixed key matches the whole model only"
    );
    for suffix in ["-x", ":x", "@x", "[x"] {
        assert_eq!(
            super::window_for(&b, Some(&format!("m{suffix}")), None),
            (400_000, Some("m".to_string())),
            "prefix boundary {suffix}"
        );
    }
    assert_eq!(
        super::window_for(&b, Some("mx"), None),
        (300_000, None),
        "prefix without a delimiter is not a match"
    );
    assert_eq!(
        super::match_key(b.windows.iter().map(|(k, v)| (k.as_str(), *v)), "mx"),
        None
    );

    let plain = budget(300_000, &[0.5]);
    for (model, window, label) in [
        ("claude-opus-5-5", 1_000_000, "claude-opus-5-5"),
        ("claude-opus-5-5-high", 1_000_000, "claude-opus-5-5"),
        ("gemini-4-hydrogen-high", 1_048_576, "gemini-4-hydrogen"),
        ("gemini-4-neon@preview", 1_048_576, "gemini-4-neon"),
    ] {
        assert_eq!(
            super::window_for(&plain, Some(model), None),
            (window, Some(label.to_string())),
            "{model}"
        );
    }
    for model in ["claude-opus-5-50", "gemini-flash-worker-agy"] {
        assert_eq!(
            super::window_for(&plain, Some(model), None),
            (300_000, None),
            "{model}"
        );
    }
    assert_eq!(super::window_for(&plain, None, None), (300_000, None));
}

// SPEC-H19:AC-3 (updated for SPEC-H47 T03 ceiling: tokens caps the base)
#[test]
fn ac3_advise_text_names_the_resolved_window_and_label() -> Result<(), String> {
    let b = budget(1000, &[0.5, 0.8]);
    let suffix = "Write .storage/handoff/HANDOFF.md and continue in a new session.";

    // reported_window = 2000, tokens = 1000 => base = 1000 (tokens binds)
    let (level, text) = advise(&b, 500, Some("claude-opus-5-5"), Some(2000), 0, None)
        .ok_or("reported window crosses 0.5 of capped base 1000")?;
    assert_eq!(level, 1);
    assert_eq!(
        text,
        format!("[hkit] context-budget: ~500 tokens in context (50% of 1000 budget; window 2000 for claude-opus-5-5). {suffix}")
    );
    let (_, text) =
        advise(&b, 500, None, Some(2000), 0, None).ok_or("reported window without model")?;
    assert_eq!(
        text,
        format!("[hkit] context-budget: ~500 tokens in context (50% of 1000 budget; window 2000 for the session model). {suffix}")
    );

    // configured window = 2000, tokens = 1000 => base = 1000 (tokens binds)
    let mut configured = budget(1000, &[0.5]);
    configured.windows.insert("claude-opus-5-5".into(), 2000);
    let (_, text) = advise(&configured, 500, Some("claude-opus-5-5"), None, 0, None)
        .ok_or("configured window crosses 0.5 of capped base 1000")?;
    assert_eq!(
        text,
        format!("[hkit] context-budget: ~500 tokens in context (50% of 1000 budget; window 2000 for claude-opus-5-5). {suffix}")
    );

    // built-in window = 1_000_000, tokens = 1000 => base = 1000 (tokens binds)
    // Use 600 tokens (60% of 1000) to cross only the first threshold (0.5)
    let (_, text) = advise(&b, 600, Some("claude-opus-5-5"), None, 0, None)
        .ok_or("built-in window crosses 0.5 of capped base 1000")?;
    assert_eq!(
        text,
        format!("[hkit] context-budget: ~600 tokens in context (60% of 1000 budget; window 1000000 for claude-opus-5-5). {suffix}")
    );

    // fallback: tokens = 1000, no window => base = 1000
    let (_, text) = advise(&b, 500, None, None, 0, None).ok_or("fallback window crosses 0.5")?;
    assert_eq!(
        text,
        format!("[hkit] context-budget: ~500 tokens in context (50% of 1000). {suffix}")
    );

    // Window binds: tokens >= window, so base = window
    let b2 = budget(1_000_000, &[0.5, 0.8]);
    let (_, text) = advise(&b2, 500_000, Some("claude-opus-5-5"), None, 0, None)
        .ok_or("built-in window crosses 0.5, tokens >= window")?;
    assert_eq!(
        text,
        format!("[hkit] context-budget: ~500000 tokens in context (50% of 1000000 for claude-opus-5-5). {suffix}")
    );
    Ok(())
}

// SPEC-H47:AC-1
#[test]
fn spec_h47_ac1_advise_names_same_agent_and_model() -> Result<(), String> {
    let b = budget(1000, &[0.5, 0.8]);

    // With continue_with, the text names the agent and model.
    let (level, text) = advise(
        &b,
        600,
        Some("nvidia/nvidia/nemotron-3-ultra-550b-a55b"),
        None,
        0,
        Some(("pi", "nvidia/nvidia/nemotron-3-ultra-550b-a55b")),
    )
    .ok_or("must advise at 60%")?;
    assert_eq!(level, 1);
    assert!(
        text.contains("--agent pi --model nvidia/nvidia/nemotron-3-ultra-550b-a55b"),
        "must contain orca command: {text}"
    );
    assert!(
        text.contains("Do not switch agent or model"),
        "must contain Do not switch agent or model: {text}"
    );

    // None gives today's text byte for byte.
    let (_, text_none) = advise(
        &b,
        600,
        Some("nvidia/nvidia/nemotron-3-ultra-550b-a55b"),
        None,
        0,
        None,
    )
    .ok_or("must advise")?;
    let expected = "[hkit] context-budget: ~600 tokens in context (60% of 1000). Write .storage/handoff/HANDOFF.md and continue in a new session.";
    assert_eq!(text_none, expected, "None must match today's text exactly");

    // reported_window = 1_000_000 with 60-char model and agent 'antigravity' <= 400 chars.
    // The label equals the model, so ' for <label>' is dropped.
    let long_model = "nvidia/nvidia/nemotron-3-ultra-550b-a55b"; // 53 chars
    let b2 = budget(1_000_000, &[0.4]);
    let (_, text_long) = advise(
        &b2,
        400_000,
        Some(long_model),
        Some(1_000_000),
        0,
        Some(("antigravity", long_model)),
    )
    .ok_or("must advise at 40%")?;
    assert!(
        text_long.len() <= 400,
        "text must be <= 400 chars, got {}",
        text_long.len()
    );
    assert!(
        text_long.contains("--agent antigravity --model nvidia/nvidia/nemotron-3-ultra-550b-a55b"),
        "must contain orca command: {text_long}"
    );
    assert!(
        !text_long.contains(" for nvidia/nvidia/nemotron-3-ultra-550b-a55b"),
        "label equal to model must be dropped: {text_long}"
    );

    // Bug fix: when label equals model (via reported_window), parentheses are balanced.
    // reported_window = 1_000_000 with model m, continue_with Some(("pi", m)) where label == m.
    let m = "claude-opus-5-5";
    let b3 = budget(1_000_000, &[0.4]);
    let (_, text_balanced) = advise(&b3, 400_000, Some(m), Some(1_000_000), 0, Some(("pi", m)))
        .ok_or("must advise at 40%")?;
    assert!(
        text_balanced.contains("of 1000000). Write"),
        "parentheses must be balanced: {text_balanced}"
    );
    assert!(
        text_balanced.contains("--agent pi --model claude-opus-5-5"),
        "must contain orca command: {text_balanced}"
    );

    Ok(())
}

// SPEC-H47:AC-5
#[test]
fn spec_h47_ac5_handoff_at_40_percent_of_capped_budget() -> Result<(), String> {
    // tokens: 300000, warn_at: [0.4, 0.8]
    let b = budget(300_000, &[0.4, 0.8]);

    // 1. claude-opus-5-5 (built-in 1M), no reported window:
    //    base = min(1_000_000, 300_000) = 300_000 (tokens binds)
    //    level 1 at 120_000 (40% of 300_000), level 2 at 240_000 (80% of 300_000)
    assert!(
        advise(&b, 119_999, Some("claude-opus-5-5"), None, 0, None).is_none(),
        "none at 119999"
    );

    let (level, text) =
        advise(&b, 120_000, Some("claude-opus-5-5"), None, 0, None).ok_or("level 1 at 120000")?;
    assert_eq!(level, 1, "level 1 at 120000");
    assert!(text.contains("120000"), "text: {text}");
    assert!(text.contains("40%"), "text: {text}");
    assert!(
        text.contains("300000 budget; window 1000000"),
        "capped wording: {text}"
    );
    assert!(
        !text.contains("Overdue: "),
        "level 1 must not have Overdue: {text}"
    );
    assert!(text.len() <= 400, "text <= 400 chars: {}", text.len());

    let (level, text) =
        advise(&b, 240_000, Some("claude-opus-5-5"), None, 1, None).ok_or("level 2 at 240000")?;
    assert_eq!(level, 2, "level 2 at 240000");
    assert!(text.contains("240000"), "text: {text}");
    assert!(text.contains("80%"), "text: {text}");
    assert!(
        text.contains("Overdue: "),
        "level 2 (last) must have Overdue: {text}"
    );
    assert!(text.len() <= 400, "text <= 400 chars: {}", text.len());

    // 2. reported window 128_000: base = min(128_000, 300_000) = 128_000 (window binds)
    //    level 1 at 51_200 (40% of 128_000)
    let (level, text) = advise(&b, 51_200, Some("custom-model"), Some(128_000), 0, None)
        .ok_or("level 1 at 51200 with reported window 128000")?;
    assert_eq!(level, 1, "level 1 at 51200");
    assert!(text.contains("51200"), "text: {text}");
    assert!(text.contains("40%"), "text: {text}");
    // Window binds, so no 'budget;' wording
    assert!(
        !text.contains("budget;"),
        "window binds, no budget wording: {text}"
    );
    assert!(text.contains("128000"), "text: {text}");
    assert!(text.len() <= 400, "text <= 400 chars: {}", text.len());

    // 3. single-entry warn_at: [0.5] - level 1 has no Overdue:
    let b_single = budget(300_000, &[0.5]);
    let (level, text) = advise(&b_single, 150_000, Some("claude-opus-5-5"), None, 0, None)
        .ok_or("level 1 at 150000 with single warn_at")?;
    assert_eq!(level, 1);
    assert!(
        !text.contains("Overdue: "),
        "single warn_at must not have Overdue: {text}"
    );
    assert!(text.len() <= 400, "text <= 400 chars: {}", text.len());

    // 4. Every variant is <= 400 chars (tested above)
    // Also test with continue_with to ensure the orca command fits
    let (_, text) = advise(
        &b,
        120_000,
        Some("claude-opus-5-5"),
        None,
        0,
        Some(("pi", "claude-opus-5-5")),
    )
    .ok_or("with continue_with")?;
    assert!(
        text.len() <= 400,
        "continue_with text <= 400 chars: {}",
        text.len()
    );
    assert!(
        text.contains("--agent pi --model claude-opus-5-5"),
        "{text}"
    );

    // 5. Longest variant: reported_window = 1_000_000, 60-char model, agent antigravity,
    //    at last level (level 2) of [0.4, 0.8] => Overdue prefix, must be <= 400 chars.
    let long_model = "nvidia/nvidia/nemotron-3-ultra-550b-a55b"; // 53 chars
    let b2 = budget(300_000, &[0.4, 0.8]);
    let (level, text) = advise(
        &b2,
        240_000,
        Some(long_model),
        Some(1_000_000),
        1,
        Some(("antigravity", long_model)),
    )
    .ok_or("must advise at 80% with Overdue")?;
    assert_eq!(level, 2, "level 2 at 240000");
    assert!(
        text.starts_with("Overdue: "),
        "must start with Overdue: {text}"
    );
    assert!(
        text.len() <= 400,
        "longest variant with Overdue must be <= 400 chars, got {}",
        text.len()
    );
    assert!(
        text.contains("--agent antigravity --model nvidia/nvidia/nemotron-3-ultra-550b-a55b"),
        "must contain orca command: {text}"
    );
    assert!(
        !text.contains(" for nvidia/nvidia/nemotron-3-ultra-550b-a55b"),
        "label equal to model must be dropped: {text}"
    );

    Ok(())
}
