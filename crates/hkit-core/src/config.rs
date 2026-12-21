//! Sans-IO `harness.yaml` configuration parser and fail-closed validator.

use crate::context_budget::{self, ContextBudget};
use crate::{HookDecision, ModelPool};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Stack identifiers are lowercase snake_case and must name a loaded language pack.
pub fn is_valid_stack_name(name: &str) -> bool {
    let bytes = name.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 32
        && bytes[0].is_ascii_lowercase()
        && bytes[1..]
            .iter()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || *b == b'_')
}

/// Named harness profiles; safety guardrails are shared by all of them (SPEC-H59 AC-3).
const HARNESS_PROFILES: [&str; 3] = ["frontier", "middle", "local"];

/// Whether `name` is one of the three named harness profiles.
fn is_valid_profile(name: &str) -> bool {
    HARNESS_PROFILES.contains(&name)
}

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
/// SPEC-H39 T06: how the completion_proof stop gate auto-verifies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum CompletionProofAutoVerify {
    #[default]
    Always,
    Receipt,
}

impl CompletionProofAutoVerify {
    pub fn is_always(&self) -> bool {
        matches!(self, Self::Always)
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
    pub verify_commands: BTreeMap<String, Vec<String>>,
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
    /// SPEC-H59 AC-2/AC-3: named capability profile. When absent the effective
    /// profile resolves from `model_tier` and falls back to `local`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile: Option<String>,
    /// Declared model capability tier. A value outside the named profiles is
    /// unknown and resolves conservatively to `local`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub model_tier: Option<String>,
    /// One-line statement of what agents should do in this repo.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<String>,
    /// Repo-relative references the harness must follow.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub references: Vec<String>,
    /// What agents must not do in this repo.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub non_goals: Vec<String>,
    #[serde(default)]
    pub context_budget: Option<ContextBudget>,
    /// Symbol-map setup hook; `None` or `enabled: false` is a complete no-op.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub context_map: Option<ContextMapConfig>,
    /// SPEC-H39 T06: top-level (not inside `features:`). Absent means `always`.
    #[serde(default, skip_serializing_if = "CompletionProofAutoVerify::is_always")]
    pub completion_proof_auto_verify: CompletionProofAutoVerify,
    /// Per-group feature modes (SPEC-H38); absent = every group `deny` (today's behaviour).
    #[serde(default, skip_serializing_if = "crate::FeatureModes::is_default")]
    pub features: crate::features::FeatureModes,
}

impl HarnessConfig {
    /// The effective named profile (SPEC-H59 AC-3): an explicit `profile` wins;
    /// otherwise a `model_tier` naming a profile selects it; anything unknown or
    /// absent falls back to the conservative `local` profile.
    pub fn resolved_profile(&self) -> &'static str {
        if let Some(profile) = self.profile.as_deref() {
            return match profile {
                "frontier" => "frontier",
                "middle" => "middle",
                _ => "local",
            };
        }
        match self.model_tier.as_deref() {
            Some("frontier") => "frontier",
            Some("middle") => "middle",
            _ => "local",
        }
    }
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

/// Parse raw YAML/JSON config text into a JSON object (fail closed).
fn parse_config_object(
    raw: &str,
    label: &str,
) -> Result<serde_json::Map<String, serde_json::Value>, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err(format!("{label} is empty"));
    }
    let value: serde_json::Value =
        yaml_serde::from_str(trimmed).map_err(|e| format!("invalid {label}: {e}"))?;
    match value {
        serde_json::Value::Object(map) => Ok(map),
        _ => Err(format!("{label} must be a mapping")),
    }
}

/// Deserialize and validate a config value, naming its origin in the error.
fn validate_config_value(value: serde_json::Value, label: &str) -> Result<HarnessConfig, String> {
    let cfg: HarnessConfig =
        serde_json::from_value(value).map_err(|e| format!("invalid {label}: {e}"))?;
    let decision = validate_harness_config(&cfg);
    if decision.decision == crate::Decision::Deny {
        return Err(format!("invalid {label}: {}", decision.reason));
    }
    Ok(cfg)
}

/// Union two JSON lists, preserving first-seen order (root entries first).
/// If either side is not an array the app value wins so validation fails closed.
fn union_list_values(root: Option<serde_json::Value>, app: serde_json::Value) -> serde_json::Value {
    match (root, app) {
        (Some(serde_json::Value::Array(root_items)), serde_json::Value::Array(app_items)) => {
            let mut merged: Vec<serde_json::Value> =
                Vec::with_capacity(root_items.len() + app_items.len());
            for item in root_items.iter().chain(app_items.iter()) {
                if !merged.contains(item) {
                    merged.push(item.clone());
                }
            }
            serde_json::Value::Array(merged)
        }
        (_, app) => app,
    }
}

/// Merge an app `contract` over a root `contract`; `legacy` is unioned so an
/// app config can never drop a root legacy exemption.
fn merge_contract(root: &mut serde_json::Map<String, serde_json::Value>, app: serde_json::Value) {
    let serde_json::Value::Object(app_map) = app else {
        root.insert("contract".to_string(), app);
        return;
    };
    let root_slot = root
        .entry("contract".to_string())
        .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
    let serde_json::Value::Object(root_map) = root_slot else {
        *root_slot = serde_json::Value::Object(app_map);
        return;
    };
    for (key, value) in app_map {
        if key == "legacy" {
            let merged = union_list_values(root_map.remove(&key), value);
            root_map.insert(key, merged);
        } else {
            root_map.insert(key, value);
        }
    }
}

/// Pure Sans-IO merge of a per-app harness config over the root `.harness/config.yaml`.
///
/// The root must be a valid config on its own. Safety-floor fields are unioned
/// (`protected_paths`, `contract.legacy`, root entries first) so an app config
/// cannot weaken the floor; other fields present in the app override the root.
/// The merged result is validated and fails closed on any error.
pub fn merge_harness_config(root_raw: &str, app_raw: &str) -> Result<HarnessConfig, String> {
    let mut root = parse_config_object(root_raw, "root harness config")?;
    let app = parse_config_object(app_raw, "app harness config")?;
    validate_config_value(
        serde_json::Value::Object(root.clone()),
        "root harness config",
    )?;
    for (key, value) in app {
        match key.as_str() {
            "protected_paths" => {
                let merged = union_list_values(root.remove(&key), value);
                root.insert(key, merged);
            }
            "contract" => merge_contract(&mut root, value),
            _ => {
                root.insert(key, value);
            }
        }
    }
    validate_config_value(serde_json::Value::Object(root), "merged harness config")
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
    if let Some(reason) = validate_profile_fields(cfg) {
        return invalid_cfg(reason);
    }
    if cfg.protected_paths.iter().any(|p| p.trim().is_empty()) {
        return invalid_cfg("protected_paths entries must be non-empty".to_string());
    }
    if let Some(stacks) = &cfg.stacks {
        if stacks.is_empty() {
            return invalid_cfg("stacks must be non-empty when specified".to_string());
        }
        if let Some(s) = stacks.iter().find(|s| !is_valid_stack_name(s)) {
            return invalid_cfg(format!("stack '{s}' must match ^[a-z][a-z0-9_]{{0,31}}$"));
        }
    }
    for (stack, cmds) in &cfg.verify_commands {
        if !is_valid_stack_name(stack) {
            return invalid_cfg(format!(
                "verify_commands key '{stack}' must match ^[a-z][a-z0-9_]{{0,31}}$"
            ));
        }
        if cmds.is_empty() || cmds.iter().any(|c| c.trim().is_empty()) {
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
    if let Some(reason) = validate_routing_overrides(&cfg.routing_overrides) {
        return invalid_cfg(reason);
    }
    HookDecision::allow(
        "HG-CONFIG-OK",
        format!("valid harness.yaml for '{}'", cfg.project_name),
    )
}

/// SPEC-H59 AC-2/AC-3: profile, tier, intent, references and non-goals.
fn validate_profile_fields(cfg: &HarnessConfig) -> Option<String> {
    if let Some(profile) = cfg.profile.as_deref() {
        if !is_valid_profile(profile) {
            return Some(format!(
                "profile '{profile}' must be one of frontier, middle, local"
            ));
        }
    }
    if cfg
        .model_tier
        .as_deref()
        .is_some_and(|t| t.trim().is_empty())
    {
        return Some("model_tier must be non-empty when specified".to_string());
    }
    if cfg.intent.as_deref().is_some_and(|i| i.trim().is_empty()) {
        return Some("intent must be non-empty when specified".to_string());
    }
    if cfg.references.iter().any(|r| r.trim().is_empty()) {
        return Some("references entries must be non-empty".to_string());
    }
    if cfg.non_goals.iter().any(|g| g.trim().is_empty()) {
        return Some("non_goals entries must be non-empty".to_string());
    }
    None
}

/// Routing override constraints; blank entries fail closed.
fn validate_routing_overrides(routing: &RoutingOverrides) -> Option<String> {
    if routing
        .exclude_families
        .iter()
        .chain(routing.prefer_providers.iter())
        .any(|s| s.trim().is_empty())
    {
        return Some("routing_overrides entries must be non-empty".to_string());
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
            return Some("routing_overrides.pool_models values must be non-empty".into());
        }
    }
    for chain in &routing.fallback_chain {
        if chain.pool.trim().is_empty() || chain.providers.iter().any(|p| p.trim().is_empty()) {
            return Some(
                "routing_overrides.fallback_chain entries must have a pool and non-empty providers"
                    .into(),
            );
        }
    }
    None
}

fn invalid_cfg(reason: String) -> HookDecision {
    HookDecision::deny(
        "HG-CONFIG-INVALID",
        reason,
        "Fix harness.yaml to match schemas/harness_config.schema.json.",
    )
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
