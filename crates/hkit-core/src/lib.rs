#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use serde::{Deserialize, Serialize};
use std::fmt;

pub mod allowlist;
pub mod atr;
pub mod autoresearch;
pub mod autoresearch_proposer;
pub mod bronze;
pub mod bronze_dynamic;
mod bronze_heredoc;
mod bronze_lex;
mod bronze_names;
mod bronze_script;
pub mod comment;
pub mod complexity;
pub mod config;
pub mod context_budget;
pub mod contract;
pub mod correlate;
pub mod doc_links;
pub mod failing_checks;
pub mod features;
pub mod hook_payload;
pub mod hooks;
pub mod intel;
pub mod llm_calls;
pub mod loop_guard;
pub mod metrics;
pub mod mise;
pub mod otel;
pub mod output;
pub mod providers;
pub mod quota;
pub mod risk;
pub mod route;
pub mod shell_policy;
mod shell_scan;
mod shell_words;
pub mod verify;

#[cfg(test)]
mod feature_catalog_tests;

pub use comment::*;
pub use complexity::*;
pub use config::*;
pub use correlate::*;
pub use failing_checks::*;
pub use features::FeatureModes;
pub use hook_payload::*;
pub use hooks::*;
pub use intel::*;
pub use llm_calls::*;
pub use loop_guard::*;
pub use metrics::*;
pub use mise::*;
pub use output::*;
pub use providers::*;
pub use quota::*;
pub use route::*;
pub use shell_policy::git_commit_target_dir;
pub use verify::*;

pub const MAX_FAIL_OUTPUT_BYTES: usize = 4096;
pub const DEFAULT_PROTECTED_PATHS: &[&str] = &[
    "/Users/shibuka/orca/workspaces/alti/grouper",
    "/Users/shibuka/Projetos/alti",
    "opencode.db",
    ".claude/projects",
    ".gemini/antigravity-cli/brain",
    ".pi/agent/sessions",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Decision {
    Allow,
    Deny,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HookDecision {
    pub decision: Decision,
    pub exit_code: i32,
    pub rule_id: String,
    pub reason: String,
    pub remediation: Option<String>,
}

impl HookDecision {
    pub fn allow(rule_id: &str, reason: impl Into<String>) -> Self {
        Self {
            decision: Decision::Allow,
            exit_code: 0,
            rule_id: rule_id.to_string(),
            reason: reason.into(),
            remediation: None,
        }
    }

    pub fn deny(rule_id: &str, reason: impl Into<String>, remediation: impl Into<String>) -> Self {
        Self {
            decision: Decision::Deny,
            exit_code: 2,
            rule_id: rule_id.to_string(),
            reason: reason.into(),
            remediation: Some(remediation.into()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreToolInput {
    pub tool_name: String,
    pub command: Option<String>,
    pub target_path: Option<String>,
    /// Every path a multi-file tool writes (`apply_patch`, `patch`); empty for single-path tools.
    #[serde(default)]
    pub target_paths: Vec<String>,
    #[serde(default)]
    pub protected_paths: Vec<String>,
    /// Host that produced the payload; missing means no host-specific exemption.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host: Option<crate::hook_payload::HostKind>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EvidenceReceipt {
    pub receipt_id: String,
    pub git_sha: String,
    pub working_tree_hash: String,
    pub receipt_hash: String,
    pub verdict: String,
    pub tests_run: u64,
    pub tests_passed: u64,
    pub tests_failed: u64,
    pub stacks_checked: Vec<String>,
    pub layers_checked: Vec<String>,
    pub ratchet_status: String,
    pub timestamp_utc: String,
    pub epoch_secs: u64,
    pub command: String,
    pub summary: String,
    /// Names of the failing tests or checks; diagnostic only, not part of the receipt hash.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub failing_checks: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub features_profile: Option<String>,
}

/// Current metrics schema version. Baselines below this version are legacy and
/// are not held to the newer structural complexity metrics.
pub const SLOP_METRICS_VERSION: u32 = 4;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlopMetrics {
    pub claude_md_lines: u32,
    pub suppression_count: u32,
    pub max_file_lines: u32,
    pub crate_count: u32,
    #[serde(default)]
    pub max_function_lines: u32,
    #[serde(default)]
    pub max_nesting_depth: u32,
    #[serde(default)]
    pub duplicate_blocks: u32,
    #[serde(default)]
    pub comment_slop: u32,
    #[serde(default)]
    pub metrics_version: u32,
    #[serde(default)]
    pub tree_hash: String,
    /// blake3 of the effective slop scan roots plus pack extensions; an empty
    /// value means a baseline captured before scope tracking existed.
    #[serde(default)]
    pub scope_hash: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EtlLayerMetrics {
    pub bronze_rows: u64,
    pub silver_rows: u64,
    pub quarantine_rows: u64,
    pub unredacted_leaks: u64,
    pub max_quarantine_bps: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SymbolSignature {
    pub path: String,
    pub line: u32,
    pub kind: String,
    pub signature: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HookState {
    pub consecutive_failures: u32,
    pub last_failure_signature: Option<String>,
    pub total_denies: u32,
    #[serde(default)]
    pub recent_denies: u32,
    #[serde(default)]
    pub thrash_count: u32,
    #[serde(default)]
    pub rework_count: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelPool {
    FrontierReasoner,
    ArchReviewer,
    BulkCoder,
    FastScout,
    VisionJudge,
    // Dream Loop pools
    Orchestrator,
    Dreamer,
    Lucid,
    Architect,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveredModel {
    pub provider: String,
    pub slug: String,
    pub available: bool,
    #[serde(default)]
    pub is_deprecated: bool,
    pub status_code: Option<u16>,
    pub capability_tier: u8,
    pub cost_tier: u8,
    pub context_window: u32,
    #[serde(default)]
    pub hit_rate_bps: Option<u16>,
    #[serde(default)]
    pub supports_vision: bool,
    #[serde(default)]
    pub runtime: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RouteSelection {
    pub pool: ModelPool,
    pub primary: String,
    pub fallback: Option<String>,
    pub candidates_considered: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum RouteError {
    NoHealthyModel { pool: ModelPool },
}

impl fmt::Display for RouteError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoHealthyModel { pool } => {
                write!(f, "no healthy model available for pool {pool:?}")
            }
        }
    }
}

impl std::error::Error for RouteError {}

/// Deterministic, Sans-IO Laya weights calibrated from >= 200 real routing outcomes.
/// Reads canonical `*_weight_bps` fields; extra keys (e.g. `*_weight`, `mode`) are ignored.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayaWeights {
    pub error_weight_bps: u32,
    pub thrash_weight_bps: u32,
    pub deny_weight_bps: u32,
    pub rework_weight_bps: u32,
    pub escalate_threshold_bps: u32,
    pub sample_size: u64,
}

/// Pure outcome of a Laya escalation evaluation (no I/O, no side effects).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LayaDecision {
    pub current_pool: ModelPool,
    pub recommended_pool: ModelPool,
    pub risk_score_bps: u32,
    pub escalate_threshold_bps: u32,
    pub escalated: bool,
    pub fallback_triggered: bool,
    pub mode: String,
}

/// How `hkit verify` derives pass/fail counts from a stack's command output.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutcomeCounting {
    /// Parse `X passed / Y failed` windows from command output.
    #[default]
    Parsed,
    /// A command that exits `0` with no parsed counters counts as one passing outcome.
    ExitCode,
}

/// Declarative per-language validation profile loaded from `packs/*.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LanguagePack {
    pub language: String,
    pub extensions: Vec<String>,
    pub verify_commands: Vec<String>,
    pub symbol_prefixes: Vec<String>,
    pub suppression_markers: Vec<String>,
    #[serde(default)]
    pub red_assertion_markers: Vec<String>,
    #[serde(default)]
    pub outcome_counting: OutcomeCounting,
    /// Format-check commands run before `verify_commands` when neither is overridden.
    #[serde(default)]
    pub format_commands: Vec<String>,
    /// Manifests probed in order to pick the directory commands run in; empty means the repo root.
    #[serde(default)]
    pub work_dir_manifests: Vec<String>,
    /// Manifest filenames that select this stack under `hkit verify --diff`.
    #[serde(default)]
    pub manifests: Vec<String>,
    /// Path to the per-stack craft/best-practices doc (optional, default empty).
    #[serde(default)]
    pub best_practices: String,
    /// Checkable craft rules for the stack (optional, default empty).
    #[serde(default)]
    pub craft_rules: Vec<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hooks::{
        compute_canonical_receipt_hash, evaluate_pre_tool_use, evaluate_stop_gate,
        update_circuit_breaker,
    };
    use crate::verify::{
        evaluate_etl_layer, evaluate_slop_ratchet, evaluate_ui_api_surface, extract_public_symbols,
        format_verify_output, validate_language_pack,
    };

    fn bash(cmd: &str) -> PreToolInput {
        PreToolInput {
            tool_name: "Bash".to_string(),
            command: Some(cmd.to_string()),
            target_path: None,
            target_paths: Vec::new(),
            protected_paths: Vec::new(),
            host: None,
        }
    }

    #[test]
    fn test_pre_tool_use_shell_segmentation_and_real_alti_regressions() {
        for ok in [
            "git log -n 3",
            "git status && sed -n 1,5p Cargo.toml",
            "pytest -n auto",
            "git -C /Users/shibuka/orca/workspaces/alti/grouper status --porcelain",
            "git -C /Users/shibuka/orca/workspaces/alti/grouper log --oneline",
            "git clone --shared /Users/shibuka/orca/workspaces/alti/grouper /tmp/alti-mvp1-smoke",
            "git commit -m 'fix -n flag docs'",
        ] {
            assert_eq!(
                evaluate_pre_tool_use(&bash(ok)).decision,
                Decision::Allow,
                "expected Allow: {ok}"
            );
        }
        for bad in [
            "git commit -n -m 'wip'",
            "git status && git commit --no-verify -m 'bypass'",
            "git push --no-verify origin main",
            "kubectl create secret generic app --from-literal=GITHUB_TOKEN=ghp_1234567890abcdef",
            "curl -H 'Authorization: Bearer sk-abc1234567890def' https://example.com",
            "while true; do sleep 5; done",
            "rm -rf /Users/shibuka/orca/workspaces/alti/grouper/foo",
            "git -C /Users/shibuka/orca/workspaces/alti/grouper commit -m 'mutate bronze'",
        ] {
            let r = evaluate_pre_tool_use(&bash(bad));
            assert_eq!(r.decision, Decision::Deny, "expected Deny: {bad}");
            assert_eq!(r.exit_code, 2, "expected exit 2: {bad}");
        }
        let edit = PreToolInput {
            tool_name: "Write".to_string(),
            command: None,
            target_path: Some("/Users/shibuka/orca/workspaces/alti/grouper/README.md".to_string()),
            target_paths: Vec::new(),
            protected_paths: Vec::new(),
            host: None,
        };
        assert_eq!(evaluate_pre_tool_use(&edit).decision, Decision::Deny);
    }

    #[test]
    fn test_inline_interpreter_guard_blocks_bronze_mutation() {
        let r = evaluate_pre_tool_use(&bash(
            "python3 -c 'open(\"/Users/shibuka/orca/workspaces/alti/grouper/x\",\"w\")'",
        ));
        assert_eq!(r.decision, Decision::Deny);
        assert_eq!(r.exit_code, 2);
        assert_eq!(r.rule_id, "HG-BRONZE-READONLY");
        let node = evaluate_pre_tool_use(&bash("node -e \"require('fs').writeFileSync('/Users/shibuka/orca/workspaces/alti/grouper/x','')\""));
        assert_eq!(node.decision, Decision::Deny);
        assert_eq!(node.rule_id, "HG-BRONZE-READONLY");

        let write_data = PreToolInput {
            tool_name: "Write".to_string(),
            command: None,
            target_path: Some("data/bronze.csv".to_string()),
            target_paths: Vec::new(),
            protected_paths: vec!["data/".to_string()],
            host: None,
        };
        assert_eq!(evaluate_pre_tool_use(&write_data).exit_code, 2);
        let write_data_ml = PreToolInput {
            tool_name: "Write".to_string(),
            command: None,
            target_path: Some("data-ml/medallion.py".to_string()),
            target_paths: Vec::new(),
            protected_paths: vec!["data/".to_string()],
            host: None,
        };
        assert_eq!(
            evaluate_pre_tool_use(&write_data_ml).decision,
            Decision::Allow
        );
        let rm_data = PreToolInput {
            target_paths: Vec::new(),
            protected_paths: vec!["data/".to_string()],
            ..bash("rm -rf data/raw.parquet")
        };
        assert_eq!(evaluate_pre_tool_use(&rm_data).exit_code, 2);
        let allow_meta = PreToolInput {
            target_paths: Vec::new(),
            protected_paths: vec!["data/".to_string()],
            ..bash("rm -rf metadata.json")
        };
        assert_eq!(evaluate_pre_tool_use(&allow_meta).decision, Decision::Allow);
    }

    #[test]
    fn test_circuit_breaker_trips_at_3x_and_resets_on_success() {
        let mut state = HookState::default();
        let d1 = update_circuit_breaker(&mut state, Some("error at line 42: exit code 1"));
        assert_eq!(d1.decision, Decision::Allow);
        assert_eq!(state.consecutive_failures, 1);
        let d2 = update_circuit_breaker(&mut state, Some("error at line 99: exit code 1"));
        assert_eq!(d2.decision, Decision::Allow);
        assert_eq!(state.consecutive_failures, 2);
        assert_eq!(state.thrash_count, 1);
        let d3 = update_circuit_breaker(&mut state, Some("error at line 105: exit code 1"));
        assert_eq!(d3.decision, Decision::Deny);
        assert_eq!(d3.exit_code, 2);
        assert_eq!(d3.rule_id, "HG-CIRCUIT-BREAKER-3X");
        assert_eq!(state.consecutive_failures, 3);
        assert_eq!(state.total_denies, 1);
        assert_eq!(state.recent_denies, 1);
        assert_eq!(state.thrash_count, 2);
        let reset = update_circuit_breaker(&mut state, None);
        assert_eq!(reset.decision, Decision::Allow);
        assert_eq!(state.consecutive_failures, 0);
        assert!(state.last_failure_signature.is_none());
        assert_eq!(state.thrash_count, 0);
    }

    fn signed_receipt() -> EvidenceReceipt {
        let mut r = EvidenceReceipt {
            receipt_id: "rcpt-1".to_string(),
            git_sha: "985404b".to_string(),
            working_tree_hash: "blake3:abcdef".to_string(),
            receipt_hash: String::new(),
            verdict: "PASS".to_string(),
            tests_run: 5,
            tests_passed: 5,
            tests_failed: 0,
            stacks_checked: vec!["rust".to_string()],
            layers_checked: vec!["all".to_string()],
            ratchet_status: "PASS".to_string(),
            timestamp_utc: "2026-11-21T15:00:00Z".to_string(),
            epoch_secs: 1000,
            command: "hkit verify --diff".to_string(),
            summary: "5 passed".to_string(),
            failing_checks: Vec::new(),
            features_profile: None,
        };
        r.receipt_hash = compute_canonical_receipt_hash(&r);
        r
    }

    #[test]
    fn test_stop_gate_fail_closed_invariants_and_tamper() {
        let r = signed_receipt();
        let tree = &r.working_tree_hash;
        assert_eq!(
            evaluate_stop_gate(Some(&r), tree, 600, 1200).decision,
            Decision::Allow
        );
        assert_eq!(evaluate_stop_gate(None, tree, 600, 1200).exit_code, 2);
        let mut bad = r.clone();
        bad.verdict = "FAIL".to_string();
        assert_eq!(evaluate_stop_gate(Some(&bad), tree, 600, 1200).exit_code, 2);
        let mut zero = r.clone();
        zero.tests_run = 0;
        zero.tests_passed = 0;
        assert_eq!(
            evaluate_stop_gate(Some(&zero), tree, 600, 1200).exit_code,
            2
        );
        assert_eq!(
            evaluate_stop_gate(Some(&r), "blake3:ffffffff", 600, 1200).exit_code,
            2
        );
        assert_eq!(evaluate_stop_gate(Some(&r), tree, 600, 2000).exit_code, 2);
        let mut tampered = r.clone();
        tampered.tests_run = 7;
        let t = evaluate_stop_gate(Some(&tampered), tree, 600, 1200);
        assert_eq!(t.decision, Decision::Deny);
        assert_eq!(t.exit_code, 2);
        assert_eq!(t.rule_id, "HG-STOP-TAMPERED-RECEIPT");
    }

    #[test]
    fn test_hook_decision_allow_deny_and_hook_state_defaults() {
        let a = HookDecision::allow("RULE", "ok");
        assert_eq!(a.decision, Decision::Allow);
        assert_eq!(a.exit_code, 0);
        assert_eq!(a.remediation, None);
        let d = HookDecision::deny("RULE", "bad", "fix");
        assert_eq!(d.decision, Decision::Deny);
        assert_eq!(d.exit_code, 2);
        assert_eq!(d.remediation.as_deref(), Some("fix"));
        let state = HookState::default();
        assert_eq!(state.recent_denies, 0);
        assert_eq!(state.thrash_count, 0);
        assert_eq!(state.rework_count, 0);
    }

    #[test]
    fn test_format_verify_output_silent_pass_and_4kb_fail_cap() {
        let hash = "blake3:abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789";
        assert_eq!(
            format_verify_output(true, "very long ok log", hash),
            "PASS [blake3:abcdef012345]"
        );
        let mut big = String::from("HEAD_ERROR: test_invariant failed\n");
        big.push_str(&"x".repeat(20_000));
        big.push_str("\nTAIL_CAUSE: assertion failed at line 88");
        let out = format_verify_output(false, &big, hash);
        assert!(out.len() <= MAX_FAIL_OUTPUT_BYTES);
        assert!(out.starts_with("FAIL [blake3:abcdef012345]"));
        assert!(out.contains("HEAD_ERROR: test_invariant failed"));
        assert!(out.contains("TAIL_CAUSE: assertion failed at line 88"));
    }

    #[test]
    fn test_slop_ratchet_enforces_claude_budget_crate_limit_and_suppressions() {
        let base = SlopMetrics {
            claude_md_lines: 30,
            suppression_count: 1,
            max_file_lines: 400,
            crate_count: 2,
            ..Default::default()
        };
        assert_eq!(
            evaluate_slop_ratchet(&base, Some(&base)).decision,
            Decision::Allow
        );
        let mut too_long = base.clone();
        too_long.claude_md_lines = 81;
        assert_eq!(evaluate_slop_ratchet(&too_long, Some(&base)).exit_code, 2);
        let mut bloat = base.clone();
        bloat.crate_count = 3;
        assert_eq!(evaluate_slop_ratchet(&bloat, Some(&base)).exit_code, 2);
        let mut more = base.clone();
        more.suppression_count = 2;
        assert_eq!(evaluate_slop_ratchet(&more, Some(&base)).exit_code, 2);
    }

    #[test]
    fn test_layer_verifiers_etl_and_ui_api_surface() {
        let etl = EtlLayerMetrics {
            bronze_rows: 2140,
            silver_rows: 2139,
            quarantine_rows: 1,
            unredacted_leaks: 0,
            max_quarantine_bps: 100,
        };
        assert_eq!(evaluate_etl_layer(&etl).decision, Decision::Allow);
        assert_eq!(
            evaluate_etl_layer(&EtlLayerMetrics {
                silver_rows: 2138,
                ..etl.clone()
            })
            .exit_code,
            2
        );
        assert_eq!(
            evaluate_etl_layer(&EtlLayerMetrics {
                unredacted_leaks: 1,
                ..etl.clone()
            })
            .exit_code,
            2
        );
        assert_eq!(
            evaluate_etl_layer(&EtlLayerMetrics {
                silver_rows: 2100,
                quarantine_rows: 40,
                ..etl
            })
            .exit_code,
            2
        );
        assert_eq!(
            evaluate_ui_api_surface("<div>{DOMPurify.sanitize(html)}</div>").decision,
            Decision::Allow
        );
        assert_eq!(
            evaluate_ui_api_surface("<div dangerouslySetInnerHTML={{__html: raw}} />").exit_code,
            2
        );
        assert_eq!(
            evaluate_ui_api_surface("{\"token\": \"sk-live-secret123456\"}").exit_code,
            2
        );
        assert_eq!(
            evaluate_ui_api_surface(r#"f"Bearer {self._settings.api_key}""#).decision,
            Decision::Allow
        );
        assert_eq!(
            evaluate_ui_api_surface("bearer credential in trace").decision,
            Decision::Allow
        );
        assert_eq!(
            evaluate_ui_api_surface("Authorization: Bearer tok_canary_12345678").exit_code,
            2
        );
    }

    #[test]
    fn test_extract_public_symbols_across_rust_python_and_ts() {
        let rs = "fn private_fn() {}\npub struct Config {\n    pub x: u32,\n}\npub fn run(a: u32) -> bool {\n    true\n}\n";
        let s = extract_public_symbols("src/lib.rs", rs);
        assert_eq!(s.len(), 2);
        assert_eq!(s[0].line, 2);
        assert_eq!(s[0].signature, "pub struct Config");
        assert_eq!(s[1].line, 5);
        assert_eq!(s[1].signature, "pub fn run(a: u32) -> bool");
        let py = "def _helper():\n    pass\nclass Engine:\n    def run(self):\n        pass\n";
        let p = extract_public_symbols("mod.py", py);
        assert_eq!(p.len(), 2);
        assert_eq!(p[0].kind, "class");
        assert_eq!(p[1].kind, "fn");
        let ts = "const internal = 1;\nexport interface Opts {\n  a: string;\n}\nexport function boot(dir: string) {\n}\n";
        let t = extract_public_symbols("plugin.ts", ts);
        assert_eq!(t.len(), 2);
        assert_eq!(t[0].signature, "export interface Opts");
        assert_eq!(t[1].signature, "export function boot(dir: string)");
    }

    #[test]
    fn test_validate_language_pack() {
        let good = LanguagePack {
            language: "rust".to_string(),
            extensions: vec![".rs".to_string()],
            verify_commands: vec!["cargo test".to_string()],
            symbol_prefixes: vec!["pub fn ".to_string()],
            suppression_markers: vec!["#[allow(".to_string()],
            red_assertion_markers: vec!["panicked at".to_string()],
            outcome_counting: OutcomeCounting::Parsed,
            format_commands: vec!["cargo fmt --all -- --check".to_string()],
            work_dir_manifests: Vec::new(),
            manifests: vec!["Cargo.toml".to_string()],
            best_practices: String::new(),
            craft_rules: Vec::new(),
        };
        assert_eq!(validate_language_pack(&good).rule_id, "HG-PACK-OK");
        let bad = LanguagePack {
            extensions: Vec::new(),
            ..good
        };
        let denied = validate_language_pack(&bad);
        assert_eq!(denied.rule_id, "HG-PACK-INVALID");
        assert_eq!(denied.exit_code, 2);
    }
}
