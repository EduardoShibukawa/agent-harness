//! Sans-IO `harness.yaml` configuration parser and fail-closed validator.

use crate::context_budget::{self, ContextBudget};
use crate::{HookDecision, ModelPool};
use serde::{Deserialize, Serialize};

const VALID_STACKS: &[&str] = &["rust", "python", "typescript"];

const fn default_quota_threshold_pct() -> u8 {
    90
}
const fn default_claude_md_max_lines() -> u32 {
    80
}
const fn default_max_file_lines() -> u32 {
    750
}
const fn default_max_crates() -> u32 {
    2
}

/// Optional per-stack verification command overrides declared in `harness.yaml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VerifyCommandOverrides {
    #[serde(default)]
    pub rust: Option<Vec<String>>,
    #[serde(default)]
    pub python: Option<Vec<String>>,
    #[serde(default)]
    pub typescript: Option<Vec<String>>,
}

impl VerifyCommandOverrides {
    /// Return overridden verify commands for a stack name, if configured.
    pub fn for_stack(&self, stack: &str) -> Option<&[String]> {
        match stack {
            "rust" => self.rust.as_deref(),
            "python" => self.python.as_deref(),
            "typescript" => self.typescript.as_deref(),
            _ => None,
        }
    }
}

/// A path-scoped command rule from `harness.yaml`. `paths` are glob patterns
/// matched against changed paths; `run` holds the commands to execute.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PathCommandRule {
    pub paths: Vec<String>,
    pub run: Vec<String>,
}

impl PathCommandRule {
    /// Fail-closed: a rule must have at least one non-blank path and command.
    pub fn is_valid(&self) -> bool {
        let non_blank =
            |items: &[String]| !items.is_empty() && items.iter().all(|s| !s.trim().is_empty());
        non_blank(&self.paths) && non_blank(&self.run)
    }
}

/// Configurable anti-slop budget ceilings for `hkit verify --ratchet`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SlopBudget {
    #[serde(default = "default_claude_md_max_lines")]
    pub claude_md_max_lines: u32,
    #[serde(default = "default_max_file_lines")]
    pub max_file_lines: u32,
    #[serde(default)]
    pub max_suppressions: u32,
    #[serde(default = "default_max_crates")]
    pub max_crates: u32,
    #[serde(default)]
    pub scan_roots: Vec<String>,
}

impl Default for SlopBudget {
    fn default() -> Self {
        Self {
            claude_md_max_lines: default_claude_md_max_lines(),
            max_file_lines: default_max_file_lines(),
            max_suppressions: 0,
            max_crates: default_max_crates(),
            scan_roots: Vec::new(),
        }
    }
}

/// Optional per-pool preferred model slug overrides.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PoolModelOverrides {
    #[serde(default)]
    pub frontier_reasoner: Option<String>,
    #[serde(default)]
    pub arch_reviewer: Option<String>,
    #[serde(default)]
    pub bulk_coder: Option<String>,
    #[serde(default)]
    pub fast_scout: Option<String>,
    #[serde(default)]
    pub vision_judge: Option<String>,
    // Dream Loop pools
    #[serde(default)]
    pub orchestrator: Option<String>,
    #[serde(default)]
    pub dreamer: Option<String>,
    #[serde(default)]
    pub lucid: Option<String>,
    #[serde(default)]
    pub architect: Option<String>,
}

impl PoolModelOverrides {
    /// Return optional preferred model slug for a given pool.
    pub fn for_pool(&self, pool: ModelPool) -> Option<&str> {
        match pool {
            ModelPool::FrontierReasoner => self.frontier_reasoner.as_deref(),
            ModelPool::ArchReviewer => self.arch_reviewer.as_deref(),
            ModelPool::BulkCoder => self.bulk_coder.as_deref(),
            ModelPool::FastScout => self.fast_scout.as_deref(),
            ModelPool::VisionJudge => self.vision_judge.as_deref(),
            // Dream Loop pools
            ModelPool::Orchestrator => self.orchestrator.as_deref(),
            ModelPool::Dreamer => self.dreamer.as_deref(),
            ModelPool::Lucid => self.lucid.as_deref(),
            ModelPool::Architect => self.architect.as_deref(),
        }
    }
}

/// Optional routing policy overrides declared in `harness.yaml`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoutingOverrides {
    #[serde(default)]
    pub exclude_families: Vec<String>,
    #[serde(default)]
    pub prefer_providers: Vec<String>,
    #[serde(default)]
    pub pool_models: PoolModelOverrides,
    /// Ordered fallback chain per pool; earlier entries are tried first
    /// (e.g. `cent-ai/qwen3:8b-flash-free` before `ollama/qwen3.8:27b`).
    #[serde(default)]
    pub fallback_chain: Vec<PoolFallbackChain>,
}

/// A pool-specific ordered provider/model chain used when the primary
/// selection is unavailable or quota-exhausted.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PoolFallbackChain {
    pub pool: String,
    /// Ordered model slugs (provider-prefixed) or bare provider names.
    pub providers: Vec<String>,
}

impl RoutingOverrides {
    /// Return the configured fallback chain for `pool`, matched case-insensitively
    /// against snake_case pool names (e.g. `bulk_coder`, `bulk-coder`).
    pub fn fallback_for_pool(&self, pool: ModelPool) -> Option<&PoolFallbackChain> {
        let wanted = match pool {
            ModelPool::FrontierReasoner => "frontier_reasoner",
            ModelPool::ArchReviewer => "arch_reviewer",
            ModelPool::BulkCoder => "bulk_coder",
            ModelPool::FastScout => "fast_scout",
            ModelPool::VisionJudge => "vision_judge",
            // Dream Loop pools
            ModelPool::Orchestrator => "orchestrator",
            ModelPool::Dreamer => "dreamer",
            ModelPool::Lucid => "lucid",
            ModelPool::Architect => "architect",
        };
        self.fallback_chain
            .iter()
            .find(|c| c.pool.trim().to_ascii_lowercase().replace('-', "_") == wanted)
    }
}

/// Spec IDs or repo-relative globs exempted by the typed doc chain.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ContractConfig {
    #[serde(default)]
    pub legacy: Vec<String>,
    #[serde(default)]
    pub vision: Option<String>,
}

/// Symbol-map generation and instruction-merge settings for per-worktree setup.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default = "ContextMapConfig::default")]
pub struct ContextMapConfig {
    pub enabled: bool,
    pub max_files: u32,
    pub max_chars: u32,
    pub instruction_path: String,
}

impl Default for ContextMapConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            max_files: 12,
            max_chars: 4000,
            instruction_path: ".storage/h30_map.md".into(),
        }
    }
}
/// Thin per-project portability contract matching `schemas/harness_config.schema.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HarnessConfig {
    pub version: u32,
    pub project_name: String,
    #[serde(default)]
    pub protected_paths: Vec<String>,
    #[serde(default)]
    pub stacks: Option<Vec<String>>,
    #[serde(default)]
    pub verify_commands: VerifyCommandOverrides,
    /// Path-scoped commands run by `hkit verify` (all commands on non-diff,
    /// diff-matched commands on `--diff`).
    #[serde(default)]
    pub verify_rules: Vec<PathCommandRule>,
    /// Path-scoped commands run as post-checks by the Stop hook.
    #[serde(default)]
    pub post_checks: Vec<PathCommandRule>,
    #[serde(default)]
    pub slop_budget: SlopBudget,
    #[serde(default = "default_quota_threshold_pct")]
    pub quota_threshold_pct: u8,
    #[serde(default)]
    pub routing_overrides: RoutingOverrides,
    /// Opaque self-improvement loop settings consumed by the Python pipeline.
    /// Kept as raw data so Rust validation stays strict about the core contract
    /// while the Python side owns the schema for this extension block.
    #[serde(default)]
    pub self_improvement: serde_json::Value,
    #[serde(default)]
    pub contract: ContractConfig,
    #[serde(default)]
    pub context_budget: Option<ContextBudget>,
    /// Symbol-map setup hook; `None` or `enabled: false` is a complete no-op.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_map: Option<ContextMapConfig>,
}

/// Parse a `harness.yaml` (YAML or JSON) string and fail closed on any invalid
/// syntax, unknown field, or schema constraint violation.
pub fn parse_harness_config(raw: &str) -> Result<HarnessConfig, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("harness.yaml is empty".to_string());
    }
    let cfg: HarnessConfig = if trimmed.starts_with('{') {
        serde_json::from_str(trimmed).map_err(|e| format!("invalid harness config JSON: {e}"))?
    } else {
        yaml_serde::from_str(trimmed).map_err(|e| format!("invalid harness.yaml: {e}"))?
    };
    let decision = validate_harness_config(&cfg);
    if decision.decision == crate::Decision::Deny {
        return Err(decision.reason);
    }
    Ok(cfg)
}

/// Fail-closed validation of all semantic constraints in `HarnessConfig`.
pub fn validate_harness_config(cfg: &HarnessConfig) -> HookDecision {
    if cfg.version != 1 {
        return invalid_cfg(format!("unsupported version {}, expected 1", cfg.version));
    }
    if let Some(b) = &cfg.context_budget {
        if let Err(e) = context_budget::validate(b) {
            return invalid_cfg(format!("context_budget: {e}"));
        }
    }
    if let Some(m) = &cfg.context_map {
        if m.max_files < 1 || m.max_chars < 200 || m.instruction_path.trim().is_empty() {
            return invalid_cfg("context_map: invalid max_files/max_chars/instruction_path".into());
        }
    }
    let name = cfg.project_name.trim();
    if name.is_empty() || name.len() > 100 {
        return invalid_cfg("project_name must be 1..=100 non-whitespace chars".to_string());
    }
    if cfg
        .contract
        .vision
        .as_deref()
        .is_some_and(|v| v.trim().is_empty())
    {
        return invalid_cfg("contract.vision must be non-empty when specified".to_string());
    }
    if cfg.protected_paths.iter().any(|p| p.trim().is_empty()) {
        return invalid_cfg("protected_paths entries must be non-empty".to_string());
    }
    if let Some(stacks) = &cfg.stacks {
        if stacks.is_empty() {
            return invalid_cfg("stacks must be non-empty when specified".to_string());
        }
        if let Some(s) = stacks.iter().find(|s| !VALID_STACKS.contains(&s.as_str())) {
            return invalid_cfg(format!(
                "unknown stack '{s}'; expected one of rust, python, typescript"
            ));
        }
    }
    for (stack, cmds) in [
        ("rust", &cfg.verify_commands.rust),
        ("python", &cfg.verify_commands.python),
        ("typescript", &cfg.verify_commands.typescript),
    ] {
        if cmds
            .as_ref()
            .is_some_and(|l| l.is_empty() || l.iter().any(|c| c.trim().is_empty()))
        {
            return invalid_cfg(format!(
                "verify_commands.{stack} must contain at least one non-empty command"
            ));
        }
    }
    for (field, rules) in [
        ("verify_rules", &cfg.verify_rules),
        ("post_checks", &cfg.post_checks),
    ] {
        if rules.iter().any(|r| !r.is_valid()) {
            return invalid_cfg(format!(
                "{field} rules must have non-empty paths and run lists with no blank items"
            ));
        }
    }
    if !(1..=500).contains(&cfg.slop_budget.claude_md_max_lines) {
        return invalid_cfg("slop_budget.claude_md_max_lines must be in 1..=500".to_string());
    }
    if !(50..=5000).contains(&cfg.slop_budget.max_file_lines) {
        return invalid_cfg("slop_budget.max_file_lines must be in 50..=5000".to_string());
    }
    if cfg.slop_budget.max_crates > 100 {
        return invalid_cfg("slop_budget.max_crates must be in 0..=100".to_string());
    }
    if cfg.slop_budget.max_suppressions > 10000 {
        return invalid_cfg("slop_budget.max_suppressions must be in 0..=10000".to_string());
    }
    if cfg
        .slop_budget
        .scan_roots
        .iter()
        .any(|r| r.trim().is_empty())
    {
        return invalid_cfg("slop_budget.scan_roots entries must be non-empty".to_string());
    }
    if !(1..=100).contains(&cfg.quota_threshold_pct) {
        return invalid_cfg(format!(
            "quota_threshold_pct {} must be in 1..=100",
            cfg.quota_threshold_pct
        ));
    }
    let routing = &cfg.routing_overrides;
    if routing
        .exclude_families
        .iter()
        .chain(routing.prefer_providers.iter())
        .any(|s| s.trim().is_empty())
    {
        return invalid_cfg("routing_overrides entries must be non-empty".to_string());
    }
    for pool in [
        ModelPool::FrontierReasoner,
        ModelPool::ArchReviewer,
        ModelPool::BulkCoder,
        ModelPool::FastScout,
        ModelPool::VisionJudge,
    ] {
        if routing
            .pool_models
            .for_pool(pool)
            .is_some_and(|slug| slug.trim().is_empty())
        {
            return invalid_cfg("routing_overrides.pool_models values must be non-empty".into());
        }
    }
    for chain in &routing.fallback_chain {
        if chain.pool.trim().is_empty() || chain.providers.iter().any(|p| p.trim().is_empty()) {
            return invalid_cfg(
                "routing_overrides.fallback_chain entries must have a pool and non-empty providers"
                    .into(),
            );
        }
    }
    HookDecision::allow(
        "HG-CONFIG-OK",
        format!("valid harness.yaml for '{}'", cfg.project_name),
    )
}

fn invalid_cfg(reason: String) -> HookDecision {
    HookDecision::deny(
        "HG-CONFIG-INVALID",
        reason,
        "Fix harness.yaml to match schemas/harness_config.schema.json.",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Decision;

    #[test]
    fn test_parse_root_harness_yaml_and_full_contract() -> Result<(), String> {
        let root_yaml = include_str!("../../../harness.yaml");
        let parsed = parse_harness_config(root_yaml);
        assert!(parsed.is_ok(), "root harness.yaml must parse: {parsed:?}");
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
            assert_eq!(
                cfg.verify_commands.for_stack("python").map(<[String]>::len),
                Some(2)
            );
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
        let cfg = parse_harness_config(raw)
            .map_err(|e| format!("dream-loop config must parse: {e:?}"))?;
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
    fn test_parse_harness_config_rejects_invalid_and_unknown_fields_fail_closed(
    ) -> Result<(), String> {
        for bad in [
            "",
            "version: 2\nproject_name: bad\n",
            "version: 1\nproject_name: bad\nunknown_key: true\n",
            "version: 1\nproject_name: bad\nstacks: [golang]\n",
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
            verify_commands: VerifyCommandOverrides::default(),
            verify_rules: Vec::new(),
            post_checks: Vec::new(),
            slop_budget: SlopBudget::default(),
            quota_threshold_pct: 90,
            routing_overrides: RoutingOverrides::default(),
            self_improvement: serde_json::Value::Null,
            contract: ContractConfig::default(),
            context_budget: None,
            context_map: None,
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
}
