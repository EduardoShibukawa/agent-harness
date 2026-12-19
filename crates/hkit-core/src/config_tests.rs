use super::*;
use crate::Decision;

#[test]
fn test_parse_root_harness_yaml_and_full_contract() -> Result<(), String> {
    let root_yaml = include_str!("../../../.harness/config.yaml");
    let parsed = parse_harness_config(root_yaml);
    assert!(
        parsed.is_ok(),
        "root .harness/config.yaml must parse: {parsed:?}"
    );
    if let Ok(cfg) = parsed {
        assert_eq!(cfg.version, 1);
        assert_eq!(cfg.project_name, "agent-harness");
        assert_eq!(cfg.quota_threshold_pct, 90);
        assert_eq!(cfg.slop_budget.max_crates, 2);
        assert!(cfg.protected_paths.iter().any(|p| p == "opencode.db"));
    }

    let rich = r#"
version: 1
project_name: "alti-grouper" # inline comment
protected_paths:
  - data/
  - '/Users/shibuka/orca/workspaces/alti/grouper'
stacks: [python]
verify_commands:
  python:
    - "uv run ruff check ."
    - "uv run pytest -q tests/unit"
slop_budget:
  claude_md_max_lines: 120
  max_file_lines: 800
  max_crates: 0
quota_threshold_pct: 85
routing_overrides:
  exclude_families: [anthropic]
  prefer_providers: [antigravity, cent-ai]
  pool_models:
    vision_judge: antigravity/gemini-4-neon
  fallback_chain:
    - pool: bulk_coder
      providers: [cent-ai/qwen3:8b-flash-free, deepseek/deepseek-chat, ollama/qwen3.8:27b]
    - pool: fast_scout
      providers: [cent-ai/qwen3:8b-flash-free, ollama/qwen3.8:27b]
"#;
    let ok = parse_harness_config(rich);
    assert!(ok.is_ok(), "rich YAML must parse: {ok:?}");
    if let Ok(cfg) = ok {
        assert_eq!(cfg.quota_threshold_pct, 85);
        assert_eq!(cfg.slop_budget.claude_md_max_lines, 120);
        assert_eq!(
            cfg.routing_overrides
                .pool_models
                .for_pool(ModelPool::VisionJudge),
            Some("antigravity/gemini-4-neon")
        );
        let chain = cfg
            .routing_overrides
            .fallback_for_pool(ModelPool::BulkCoder);
        assert!(chain.is_some(), "bulk fallback chain present");
        assert_eq!(chain.map(|c| c.providers.len()), Some(3));
        assert_eq!(
            chain.and_then(|c| c.providers.first().map(String::as_str)),
            Some("cent-ai/qwen3:8b-flash-free")
        );
        assert!(cfg
            .routing_overrides
            .fallback_for_pool(ModelPool::FastScout)
            .is_some());
        assert!(cfg
            .routing_overrides
            .fallback_for_pool(ModelPool::FrontierReasoner)
            .is_none());
        assert_eq!(cfg.verify_commands.get("python").map(Vec::len), Some(2));
    }
    let bad_chain = r#"
version: 1
project_name: bad-chain
routing_overrides:
  fallback_chain:
    - pool: bulk_coder
      providers: [""]
"#;
    assert!(parse_harness_config(bad_chain).is_err());
    Ok(())
}

#[test]
fn contract_legacy_parses_inline_and_defaults_to_empty_when_absent() -> Result<(), String> {
    let with_contract = r#"
version: 1
project_name: contract-inline
contract:
  legacy: ["SPEC-H01", "specs/*.md"]
"#;
    let cfg = parse_harness_config(with_contract)
        .map_err(|e| format!("inline contract must parse: {e:?}"))?;
    assert_eq!(cfg.contract.legacy, vec!["SPEC-H01", "specs/*.md"]);

    let without_contract = "version: 1\nproject_name: no-contract\n";
    let cfg = parse_harness_config(without_contract)
        .map_err(|e| format!("config without contract: {e:?}"))?;
    assert_eq!(cfg.contract, ContractConfig::default());
    assert!(cfg.contract.legacy.is_empty());
    Ok(())
}

#[test]
fn contract_vision_and_slop_scan_roots_parse_and_default() -> Result<(), String> {
    let with_keys = r#"
version: 1
project_name: portability
contract:
  legacy: ["SPEC-H06"]
  vision: docs/VISION.md
slop_budget:
  scan_roots: [altpay, common, etl, src, scripts, web/src]
"#;
    let cfg = parse_harness_config(with_keys)
        .map_err(|e| format!("inline vision and scan_roots must parse: {e:?}"))?;
    assert_eq!(cfg.contract.vision.as_deref(), Some("docs/VISION.md"));
    assert_eq!(
        cfg.slop_budget.scan_roots,
        vec!["altpay", "common", "etl", "src", "scripts", "web/src"]
    );

    let without_keys = "version: 1\nproject_name: no-portability\n";
    let cfg = parse_harness_config(without_keys)
        .map_err(|e| format!("config without vision and scan_roots: {e:?}"))?;
    assert_eq!(cfg.contract.vision, None);
    assert!(cfg.slop_budget.scan_roots.is_empty());
    Ok(())
}

#[test]
fn slop_budget_max_suppressions_parses_and_fails_closed() -> Result<(), String> {
    let with_max = r#"
version: 1
project_name: suppressions
slop_budget:
  max_suppressions: 10000
"#;
    let cfg = parse_harness_config(with_max)
        .map_err(|e| format!("max_suppressions=10000 must parse: {e:?}"))?;
    assert_eq!(cfg.slop_budget.max_suppressions, 10000);

    for bad in ["10001", "-1"] {
        let raw =
            format!("version: 1\nproject_name: bad\nslop_budget:\n  max_suppressions: {bad}\n");
        assert!(
            parse_harness_config(&raw).is_err(),
            "max_suppressions={bad} must fail closed"
        );
    }

    let omitted = "version: 1\nproject_name: no-suppressions\n";
    let cfg = parse_harness_config(omitted)
        .map_err(|e| format!("config without max_suppressions: {e:?}"))?;
    assert_eq!(cfg.slop_budget.max_suppressions, 0);
    assert_eq!(SlopBudget::default().max_suppressions, 0);
    Ok(())
}

#[test]
fn test_dream_loop_pools_and_self_improvement_extension_parse() -> Result<(), String> {
    let raw = r#"
version: 1
project_name: dream-loop
routing_overrides:
  pool_models:
    orchestrator: openrouter/nvidia/nemotron-ultra:free
    dreamer: cent-ai/qwen3:8b-flash-free
    lucid: openrouter/google/gemini-1.5-pro
    architect: cent-ai/qwen3:8b-flash-free
self_improvement:
  loop:
    interval_min: 60
  promotion_criteria:
    min_success_rate_improvement_pct: 5.0
"#;
    let cfg =
        parse_harness_config(raw).map_err(|e| format!("dream-loop config must parse: {e:?}"))?;
    assert_eq!(
        cfg.routing_overrides
            .pool_models
            .for_pool(ModelPool::Orchestrator),
        Some("openrouter/nvidia/nemotron-ultra:free")
    );
    assert_eq!(
        cfg.routing_overrides
            .pool_models
            .for_pool(ModelPool::Dreamer),
        Some("cent-ai/qwen3:8b-flash-free")
    );
    assert_eq!(
        cfg.routing_overrides.pool_models.for_pool(ModelPool::Lucid),
        Some("openrouter/google/gemini-1.5-pro")
    );
    assert_eq!(
        cfg.routing_overrides
            .pool_models
            .for_pool(ModelPool::Architect),
        Some("cent-ai/qwen3:8b-flash-free")
    );
    assert_eq!(
        cfg.self_improvement["loop"]["interval_min"],
        serde_json::json!(60)
    );
    Ok(())
}

#[test]
fn test_parse_harness_config_rejects_invalid_and_unknown_fields_fail_closed() -> Result<(), String>
{
    for bad in [
        "",
        "version: 2\nproject_name: bad\n",
        "version: 1\nproject_name: bad\nunknown_key: true\n",
        "version: 1\nproject_name: bad\nstacks: [Go]\n",
        "version: 1\nproject_name: bad\nquota_threshold_pct: 0\n",
        "version: 1\nproject_name: bad\nquota_threshold_pct: 101\n",
        "version: 1\n\tproject_name: tabbed\n",
        "version: 1\nproject_name: bad\nverify_commands:\n  python: []\n",
        r#"{"version": 1, "project_name": "ok", "extra": 1}"#,
    ] {
        assert!(
            parse_harness_config(bad).is_err(),
            "must fail closed: {bad}"
        );
    }
    let invalid_struct = HarnessConfig {
        version: 1,
        project_name: "ok".into(),
        protected_paths: vec![String::new()],
        stacks: None,
        verify_commands: std::collections::BTreeMap::new(),
        verify_rules: Vec::new(),
        post_checks: Vec::new(),
        slop_budget: SlopBudget::default(),
        quota_threshold_pct: 90,
        routing_overrides: RoutingOverrides::default(),
        self_improvement: serde_json::Value::Null,
        contract: ContractConfig::default(),
        profile: None,
        model_tier: None,
        intent: None,
        references: Vec::new(),
        non_goals: Vec::new(),
        context_budget: None,
        context_map: None,
        features: Default::default(),
        completion_proof_auto_verify: Default::default(),
    };
    let dec = validate_harness_config(&invalid_struct);
    assert_eq!(
        (dec.decision, dec.exit_code, dec.rule_id.as_str()),
        (Decision::Deny, 2, "HG-CONFIG-INVALID")
    );
    Ok(())
}
#[test]
fn ws6_fallback_chain_parses_and_resolves() -> Result<(), String> {
    let raw = r#"
version: 1
project_name: ws6
routing_overrides:
  pool_models:
    bulk_coder: cent-ai/qwen3:8b-flash-free
  fallback_chain:
    - pool: bulk_coder
      providers:
        - cent-ai/qwen3:8b-flash-free
        - cent-ai/qwen3:14b-free
        - deepseek/deepseek-chat
        - ollama/qwen3.8:27b
    - pool: fast_scout
      providers:
        - cent-ai/qwen3:8b-flash-free
        - ollama/qwen3.8:27b
"#;
    let cfg = parse_harness_config(raw).map_err(|e| format!("valid ws6 config: {e:?}"))?;
    let chain = cfg
        .routing_overrides
        .fallback_for_pool(ModelPool::BulkCoder)
        .ok_or_else(|| "bulk chain missing".to_string())?;
    assert_eq!(
        chain.providers,
        vec![
            "cent-ai/qwen3:8b-flash-free".to_string(),
            "cent-ai/qwen3:14b-free".to_string(),
            "deepseek/deepseek-chat".to_string(),
            "ollama/qwen3.8:27b".to_string(),
        ]
    );
    // Dash-case pool names resolve too.
    assert!(cfg
        .routing_overrides
        .fallback_for_pool(ModelPool::FastScout)
        .is_some());
    // Unknown pool has no chain.
    assert!(cfg
        .routing_overrides
        .fallback_for_pool(ModelPool::VisionJudge)
        .is_none());
    Ok(())
}

#[test]
fn path_command_rules_parse_and_validate_fail_closed() -> Result<(), String> {
    let raw = r#"
version: 1
project_name: rules
verify_rules:
  - paths: ["crates/**/*.rs", "harness.yaml"]
    run: ["cargo test", "hkit verify --diff"]
post_checks:
  - paths: ["src/copilot/ui/**"]
    run: ["uv run pytest -q"]
"#;
    let cfg = parse_harness_config(raw).map_err(|e| format!("valid rules: {e:?}"))?;
    assert_eq!(cfg.verify_rules.len(), 1);
    assert_eq!(
        cfg.verify_rules[0].paths,
        vec!["crates/**/*.rs", "harness.yaml"]
    );
    assert_eq!(cfg.verify_rules[0].run.len(), 2);
    assert_eq!(cfg.post_checks[0].run, vec!["uv run pytest -q"]);

    // Each invalid variant must be rejected by schema-equivalent validation.
    for bad in [
        "verify_rules:\n  - paths: []\n    run: ['echo ok']\n",
        "verify_rules:\n  - paths: ['a']\n    run: []\n",
        "verify_rules:\n  - paths: ['  ']\n    run: ['echo ok']\n",
        "post_checks:\n  - paths: ['a']\n    run: ['   ']\n",
        "post_checks:\n  - paths: ['a']\n    run: ['echo ok']\n    extra: true\n",
    ] {
        let doc = format!("version: 1\nproject_name: bad-rule\n{bad}");
        assert!(
            parse_harness_config(&doc).is_err(),
            "must fail closed: {doc}"
        );
    }
    Ok(())
}

// SPEC-H39 T06b1: absent/always/receipt parse; an invalid value fails closed.
#[test]
fn t06_completion_proof_auto_verify_parses_and_rejects_invalid() -> Result<(), String> {
    let base = "version: 1\nproject_name: t06\n";

    let absent = parse_harness_config(base)?;
    assert_eq!(
        absent.completion_proof_auto_verify,
        CompletionProofAutoVerify::Always
    );

    let always = parse_harness_config(&format!("{base}completion_proof_auto_verify: always\n"))?;
    assert_eq!(
        always.completion_proof_auto_verify,
        CompletionProofAutoVerify::Always
    );

    let receipt = parse_harness_config(&format!("{base}completion_proof_auto_verify: receipt\n"))?;
    assert_eq!(
        receipt.completion_proof_auto_verify,
        CompletionProofAutoVerify::Receipt
    );

    let invalid = parse_harness_config(&format!("{base}completion_proof_auto_verify: sometimes\n"));
    assert!(
        invalid.is_err(),
        "an unknown mode must fail closed: {invalid:?}"
    );
    Ok(())
}

// SPEC-H59:AC-2/AC-3 — profile/tier/intent/references/non_goals parse, validate and fall back.
// SPEC-H59:AC-3
#[test]
fn h59_profile_fields_parse_validate_and_fall_back() -> Result<(), String> {
    let raw = r#"
version: 1
project_name: adaptive
profile: middle
model_tier: frontier
intent: "Keep Bronze read-only"
references: [docs/VISION.md, AGENTS.md]
non_goals: ["no auto-merge"]
"#;
    let cfg = parse_harness_config(raw).map_err(|e| format!("valid profile config: {e:?}"))?;
    assert_eq!(cfg.profile.as_deref(), Some("middle"));
    assert_eq!(cfg.model_tier.as_deref(), Some("frontier"));
    assert_eq!(cfg.intent.as_deref(), Some("Keep Bronze read-only"));
    assert_eq!(cfg.references.len(), 2);
    assert_eq!(cfg.non_goals, vec!["no auto-merge"]);
    assert_eq!(cfg.resolved_profile(), "middle", "explicit profile wins");

    // Fallback: a known tier selects its profile; unknown or absent tier is conservative.
    for (tier, expected) in [
        (Some("frontier"), "frontier"),
        (Some("middle"), "middle"),
        (Some("gpt-5-unclassified"), "local"),
        (None, "local"),
    ] {
        let line = tier
            .map(|t| format!("model_tier: {t}\n"))
            .unwrap_or_default();
        let doc = format!("version: 1\nproject_name: p\n{line}");
        assert_eq!(parse_harness_config(&doc)?.resolved_profile(), expected);
    }

    for bad in [
        "profile: expert\n",
        "profile: \"\"\n",
        "model_tier: \"\"\n",
        "intent: \"  \"\n",
        "references: [ok, \"\"]\n",
        "non_goals: [\"\"]\n",
    ] {
        let doc = format!("version: 1\nproject_name: p\n{bad}");
        assert!(
            parse_harness_config(&doc).is_err(),
            "must fail closed: {doc}"
        );
    }
    Ok(())
}

// SPEC-H44:AC-3 — parser accepts exactly the stack-name pattern the schemas use.
#[test]
fn h44_stack_names_accept_and_reject_like_the_schema() {
    for name in ["go", "golang", "c_sharp", "elixir", "rust", "x9"] {
        assert!(
            is_valid_stack_name(name),
            "{name} must be a valid stack name"
        );
        let raw = format!("version: 1\nproject_name: n\nstacks: [{name}]\n");
        assert!(parse_harness_config(&raw).is_ok(), "stacks [{name}]");
        let raw = format!("version: 1\nproject_name: n\nverify_commands:\n  {name}: [echo ok]\n");
        assert!(parse_harness_config(&raw).is_ok(), "verify_commands.{name}");
    }
    let long = "a".repeat(33);
    for name in ["Go", "../go", "go/go", "", "a-b", "9go", long.as_str()] {
        assert!(!is_valid_stack_name(name), "{name:?} must be rejected");
        let raw = format!("version: 1\nproject_name: n\nstacks: [{name}]\n");
        assert!(parse_harness_config(&raw).is_err(), "stacks [{name:?}]");
        let raw =
            format!("version: 1\nproject_name: n\nverify_commands:\n  \"{name}\": [echo ok]\n");
        assert!(parse_harness_config(&raw).is_err(), "key {name:?}");
    }
}
