#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::fmt;

pub const MAX_FAIL_OUTPUT_BYTES: usize = 4096;

pub const DEFAULT_PROTECTED_PATHS: &[&str] = &[
    "/Users/shibuka/orca/workspaces/alti/grouper",
    "/Users/shibuka/Projetos/alti",
    "opencode.db",
    ".claude/projects",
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
    fn allow(rule_id: &str, reason: impl Into<String>) -> Self {
        Self {
            decision: Decision::Allow,
            exit_code: 0,
            rule_id: rule_id.to_string(),
            reason: reason.into(),
            remediation: None,
        }
    }

    fn deny(rule_id: &str, reason: impl Into<String>, remediation: impl Into<String>) -> Self {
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
    #[serde(default)]
    pub protected_paths: Vec<String>,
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
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SlopMetrics {
    pub claude_md_lines: u32,
    pub suppression_count: u32,
    pub max_file_lines: u32,
    pub crate_count: u32,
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
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelPool {
    FrontierReasoner,
    ArchReviewer,
    BulkCoder,
    FastScout,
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

/// Evaluate PreToolUse policies for shell parser safety, Bronze RO protection,
/// CLI secret exposure, and blocked sleep polling loops.
pub fn evaluate_pre_tool_use(input: &PreToolInput) -> HookDecision {
    let protected = collect_protected_paths(&input.protected_paths);

    if let Some(target) = input.target_path.as_deref() {
        if !is_read_only_tool(&input.tool_name) && path_hits_protected(target, &protected) {
            return HookDecision::deny(
                "HG-BRONZE-READONLY",
                format!("blocked mutating tool '{}' on protected Bronze path '{target}'", input.tool_name),
                "External Bronze sources are strictly READ-ONLY; use a detached worktree outside Bronze.",
            );
        }
    }

    let Some(cmd) = input.command.as_deref() else {
        return HookDecision::allow("HG-PRE-OK", "no shell command to inspect");
    };

    if let Some(reason) = detect_cli_secret_exposure(cmd) {
        return HookDecision::deny(
            "HG-SECRET-ARGV",
            reason,
            "Pass secrets via stdin, file descriptor, or secret manager rather than CLI argv literals.",
        );
    }

    let segments = split_shell_segments(cmd);
    if is_sleep_polling_loop(&segments) {
        return HookDecision::deny(
            "HG-NO-SLEEP-POLL",
            "blocked sleep polling loop in shell command",
            "Use event-driven orchestration/monitor or deterministic CLI checks instead of sleep polling loops",
        );
    }

    for seg in &segments {
        let tokens = tokenize_shell(seg);
        let Some((cmd_idx, cmd_name)) = find_command_head(&tokens) else {
            continue;
        };

        if cmd_name == "git" {
            if let Some(decision) = check_git_segment(&tokens[cmd_idx + 1..], &protected) {
                return decision;
            }
        }

        if let Some(decision) = check_protected_shell_mutation(cmd_name, &tokens[cmd_idx..], &protected) {
            return decision;
        }
    }

    HookDecision::allow("HG-PRE-OK", "command satisfies PreToolUse invariants")
}

/// Fail-closed Stop gate enforcing a valid, non-zero-test, tree-hash-matched, unexpired receipt.
pub fn evaluate_stop_gate(
    receipt: Option<&EvidenceReceipt>,
    current_tree_hash: &str,
    max_age_secs: u64,
    now_epoch_secs: u64,
) -> HookDecision {
    let Some(r) = receipt else {
        return HookDecision::deny(
            "HG-STOP-NO-RECEIPT",
            "no verification EvidenceReceipt found",
            "Run `hkit verify --diff` to produce a fresh blake3-bound receipt before stopping.",
        );
    };

    if r.verdict != "PASS" {
        return HookDecision::deny(
            "HG-STOP-VERDICT-FAIL",
            format!("latest receipt verdict is '{}', expected 'PASS'", r.verdict),
            "Fix failing checks and rerun `hkit verify --diff` until verdict is PASS.",
        );
    }

    if r.tests_run == 0 || r.tests_failed > 0 || r.tests_passed == 0 {
        return HookDecision::deny(
            "HG-STOP-ZERO-TESTS",
            format!(
                "fail-closed stop gate: tests_run={}, tests_passed={}, tests_failed={}",
                r.tests_run, r.tests_passed, r.tests_failed
            ),
            "Ensure at least one real test executes and passes via `hkit verify --diff`.",
        );
    }

    if r.working_tree_hash != current_tree_hash {
        return HookDecision::deny(
            "HG-STOP-STALE-TREE",
            format!(
                "receipt working_tree_hash '{}' does not match current tree '{}'",
                r.working_tree_hash, current_tree_hash
            ),
            "Working tree changed after verification; rerun `hkit verify --diff`.",
        );
    }

    if now_epoch_secs.saturating_sub(r.epoch_secs) > max_age_secs {
        return HookDecision::deny(
            "HG-STOP-EXPIRED-RECEIPT",
            format!(
                "receipt age {}s exceeds max_age_secs {}s",
                now_epoch_secs.saturating_sub(r.epoch_secs),
                max_age_secs
            ),
            "Rerun `hkit verify --diff` to refresh the verification receipt.",
        );
    }

    HookDecision::allow("HG-STOP-OK", "fresh content-bound PASS receipt verified")
}

/// Dynamically select primary and fallback models for a pool from discovered models,
/// excluding failed, deprecated, unavailable, or 4xx/5xx endpoints without hardcoded slugs.
pub fn select_model_route(
    pool: ModelPool,
    discovered: &[DiscoveredModel],
    failed_slugs: &[String],
) -> Result<RouteSelection, RouteError> {
    let mut healthy: Vec<&DiscoveredModel> = discovered
        .iter()
        .filter(|m| {
            m.available
                && !m.is_deprecated
                && m.status_code.unwrap_or(200) < 400
                && !failed_slugs.iter().any(|f| slugs_match(&m.slug, f))
        })
        .collect();

    if healthy.is_empty() {
        return Err(RouteError::NoHealthyModel { pool });
    }

    healthy.sort_by(|a, b| compare_models_for_pool(pool, a, b));
    let primary = healthy[0];

    let fallback = if pool == ModelPool::ArchReviewer {
        healthy
            .iter()
            .skip(1)
            .find(|m| m.provider != primary.provider)
            .or_else(|| healthy.get(1))
            .map(|m| m.slug.clone())
    } else {
        healthy.get(1).map(|m| m.slug.clone())
    };

    Ok(RouteSelection {
        pool,
        primary: primary.slug.clone(),
        fallback,
        candidates_considered: healthy.len(),
    })
}

/// Strictly escalate the active model pool on repeated failures, large diffs, or
/// security/schema changes. FrontierReasoner and ArchReviewer are terminal and
/// are never downgraded.
pub fn evaluate_escalation_policy(
    current_pool: ModelPool,
    consecutive_failures: u32,
    diff_files_count: u32,
    touches_security_or_schema: bool,
) -> ModelPool {
    if matches!(current_pool, ModelPool::FrontierReasoner | ModelPool::ArchReviewer) {
        return current_pool;
    }
    let should_escalate =
        consecutive_failures >= 2 || diff_files_count > 6 || touches_security_or_schema;
    if !should_escalate {
        return current_pool;
    }
    match current_pool {
        ModelPool::FastScout => ModelPool::BulkCoder,
        ModelPool::BulkCoder => ModelPool::FrontierReasoner,
        ModelPool::FrontierReasoner | ModelPool::ArchReviewer => current_pool,
    }
}

/// Flag token-tax hotspots (excessive pain score, rework, or file size) for
/// surgical de-slopping with human review; auto-merge is prohibited.
pub fn evaluate_curation_hotspot(pain_score: u64, rework_count: u64, file_lines: u32) -> HookDecision {
    if pain_score >= 100 || rework_count >= 10 || file_lines > 800 {
        return HookDecision::deny(
            "HG-CURATE-HOTSPOT",
            format!(
                "token-tax hotspot detected (pain={pain_score}, rework={rework_count}, lines={file_lines})"
            ),
            "Schedule surgical de-slop / module split with human review; auto-merge is prohibited.",
        );
    }
    HookDecision::allow(
        "HG-CURATE-OK",
        format!(
            "module within token-tax thresholds (pain={pain_score}, rework={rework_count}, lines={file_lines})"
        ),
    )
}

/// Track consecutive identical failures and trip a 3x circuit breaker (`exit 2`),
/// resetting immediately on any clean execution (`None`).
pub fn update_circuit_breaker(state: &mut HookState, failure_signature: Option<&str>) -> HookDecision {
    let Some(sig) = failure_signature.map(str::trim).filter(|s| !s.is_empty()) else {
        state.consecutive_failures = 0;
        state.last_failure_signature = None;
        return HookDecision::allow("HG-POST-RESET", "clean execution reset circuit breaker");
    };

    let norm = normalize_failure_signature(sig);
    if state.last_failure_signature.as_deref() == Some(norm.as_str()) {
        state.consecutive_failures = state.consecutive_failures.saturating_add(1);
    } else {
        state.consecutive_failures = 1;
        state.last_failure_signature = Some(norm);
    }

    if state.consecutive_failures >= 3 {
        state.total_denies = state.total_denies.saturating_add(1);
        return HookDecision::deny(
            "HG-CIRCUIT-BREAKER-3X",
            format!(
                "circuit breaker tripped after {} consecutive identical failures",
                state.consecutive_failures
            ),
            "Stop retrying the identical failing action; inspect the error, switch strategy, or escalate.",
        );
    }

    HookDecision::allow(
        "HG-POST-RECORDED",
        format!("recorded failure {}/3 before circuit breaker", state.consecutive_failures),
    )
}

/// Silent 1-line PASS output; deterministic <= 4096-byte bounded FAIL output preserving head & tail.
pub fn format_verify_output(passed: bool, raw_output: &str, receipt_hash: &str) -> String {
    let hex_part = receipt_hash.strip_prefix("blake3:").unwrap_or(receipt_hash);
    let short_hash: String = hex_part.chars().take(12).collect();

    if passed {
        return format!("PASS [blake3:{short_hash}]");
    }

    let header = format!("FAIL [blake3:{short_hash}]\n");
    let body = raw_output.trim();
    let full = if body.is_empty() {
        format!("{header}verification failed without diagnostic output")
    } else {
        format!("{header}{body}")
    };

    if full.len() <= MAX_FAIL_OUTPUT_BYTES {
        return full;
    }

    let marker = "\n...[truncated to <= 4096 bytes]...\n";
    let budget = MAX_FAIL_OUTPUT_BYTES.saturating_sub(header.len() + marker.len());
    let head_budget = budget / 2;
    let tail_budget = budget.saturating_sub(head_budget);

    let head = floor_utf8_prefix(body, head_budget);
    let tail = ceil_utf8_suffix(body, tail_budget);
    format!("{header}{head}{marker}{tail}")
}

/// Fail-closed anti-slop ratchet enforcing CLAUDE.md <= 80 lines, crate_count <= 2,
/// and non-increasing lint/type suppressions vs baseline.
pub fn evaluate_slop_ratchet(
    current: &SlopMetrics,
    baseline: Option<&SlopMetrics>,
) -> HookDecision {
    if current.claude_md_lines > 80 {
        return HookDecision::deny(
            "HG-RATCHET-CLAUDE-MD",
            format!("CLAUDE.md has {} lines (budget <= 80)", current.claude_md_lines),
            "Trim CLAUDE.md back to <= 80 lines; keep details in ARCHITECTURE.md or docs/.",
        );
    }

    if current.crate_count > 2 {
        return HookDecision::deny(
            "HG-RATCHET-CRATE-BLOAT",
            format!("workspace crate_count={} exceeds limit of 2 crates", current.crate_count),
            "Fold new logic into existing cohesive modules instead of adding crates.",
        );
    }

    if let Some(base) = baseline {
        if current.suppression_count > base.suppression_count {
            return HookDecision::deny(
                "HG-RATCHET-SUPPRESSIONS",
                format!(
                    "suppression_count increased from {} to {}",
                    base.suppression_count, current.suppression_count
                ),
                "Remove added # noqa, # type: ignore, @ts-expect-error, or #[allow(...)] suppressions.",
            );
        }
    }

    HookDecision::allow("HG-RATCHET-OK", "anti-slop ratchet invariants satisfied")
}

/// Deterministic ETL layer verifier: exact conservation, zero secret leaks, and quarantine bps cap.
pub fn evaluate_etl_layer(metrics: &EtlLayerMetrics) -> HookDecision {
    if metrics.bronze_rows == 0
        || metrics.bronze_rows != metrics.silver_rows.saturating_add(metrics.quarantine_rows)
    {
        return HookDecision::deny(
            "HG-LAYER-ETL-CONSERVATION",
            format!(
                "ETL conservation failed: bronze={} != silver={} + quarantine={}",
                metrics.bronze_rows, metrics.silver_rows, metrics.quarantine_rows
            ),
            "Investigate dropped or duplicated records across Bronze -> Silver/Quarantine.",
        );
    }

    if metrics.unredacted_leaks > 0 {
        return HookDecision::deny(
            "HG-LAYER-ETL-LEAK",
            format!("detected {} unredacted secret/PII leaks in ETL outputs", metrics.unredacted_leaks),
            "Run mandatory redaction across Silver, Quarantine, and Gold before publishing.",
        );
    }

    if metrics.quarantine_rows.saturating_mul(10_000)
        > metrics.bronze_rows.saturating_mul(metrics.max_quarantine_bps)
    {
        return HookDecision::deny(
            "HG-LAYER-ETL-QUARANTINE-BPS",
            format!(
                "quarantine rate ({} / {}) exceeds {} bps cap",
                metrics.quarantine_rows, metrics.bronze_rows, metrics.max_quarantine_bps
            ),
            "Inspect quarantine.parquet error_reason before promoting Gold tables.",
        );
    }

    HookDecision::allow("HG-LAYER-ETL-OK", "ETL conservation, redaction, and quarantine bps verified")
}

/// Inspect UI/API surface content for unsanitized HTML injection and leaked tokens/secrets.
pub fn evaluate_ui_api_surface(content: &str) -> HookDecision {
    if content.contains("dangerouslySetInnerHTML")
        && !content.contains("DOMPurify")
        && !content.contains("sanitize")
    {
        return HookDecision::deny(
            "HG-LAYER-UI-UNSANITIZED-HTML",
            "found dangerouslySetInnerHTML without sanitization (DOMPurify/sanitize)",
            "Sanitize rendered HTML via DOMPurify or structured JSX before rendering.",
        );
    }

    if content.contains("<script>") && (content.contains("${") || content.contains("{{")) {
        return HookDecision::deny(
            "HG-LAYER-UI-INLINE-SCRIPT",
            "found <script> tag with raw template interpolation",
            "Remove raw template interpolation from inline <script> blocks.",
        );
    }

    if let Some(reason) = detect_cli_secret_exposure(content) {
        return HookDecision::deny(
            "HG-LAYER-API-SECRET-LEAK",
            reason,
            "Strip literal tokens/secrets from API/UI payloads and use safe references.",
        );
    }

    HookDecision::allow("HG-LAYER-SURFACE-OK", "UI/API surface checks passed")
}

/// Pure surgical extractor of public API signatures across Rust, Python, and TypeScript.
pub fn extract_public_symbols(path: &str, source: &str) -> Vec<SymbolSignature> {
    let ext = path.rsplit('.').next().unwrap_or("");
    let mut symbols = Vec::new();

    for (idx, raw_line) in source.lines().enumerate() {
        let trimmed = raw_line.trim();
        let line_no = (idx + 1) as u32;

        let extracted: Option<(&str, String)> = match ext {
            "rs" => extract_rust_symbol(trimmed),
            "py" => extract_python_symbol(raw_line, trimmed),
            "ts" | "tsx" | "js" | "jsx" => extract_ts_symbol(trimmed),
            _ => None,
        };

        if let Some((kind, signature)) = extracted {
            symbols.push(SymbolSignature {
                path: path.to_string(),
                line: line_no,
                kind: kind.to_string(),
                signature,
            });
        }
    }

    symbols
}

fn extract_rust_symbol(trimmed: &str) -> Option<(&'static str, String)> {
    for (prefix, kind) in [
        ("pub async fn ", "fn"),
        ("pub fn ", "fn"),
        ("pub struct ", "struct"),
        ("pub enum ", "enum"),
        ("pub trait ", "trait"),
        ("pub const ", "const"),
    ] {
        if trimmed.starts_with(prefix) {
            let sig = trimmed
                .split('{')
                .next()
                .unwrap_or(trimmed)
                .trim()
                .trim_end_matches(';')
                .to_string();
            return Some((kind, sig));
        }
    }
    None
}

fn extract_python_symbol(raw_line: &str, trimmed: &str) -> Option<(&'static str, String)> {
    let indent = raw_line.len().saturating_sub(raw_line.trim_start().len());
    if indent > 4 {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix("class ") {
        if !rest.starts_with('_') {
            return Some(("class", trimmed.trim_end_matches(':').to_string()));
        }
    }
    for prefix in ["async def ", "def "] {
        if let Some(rest) = trimmed.strip_prefix(prefix) {
            if !rest.starts_with('_') {
                return Some(("fn", trimmed.trim_end_matches(':').to_string()));
            }
        }
    }
    None
}

fn extract_ts_symbol(trimmed: &str) -> Option<(&'static str, String)> {
    for (prefix, kind) in [
        ("export default async function ", "fn"),
        ("export default function ", "fn"),
        ("export async function ", "fn"),
        ("export function ", "fn"),
        ("export interface ", "interface"),
        ("export type ", "type"),
        ("export const ", "const"),
    ] {
        if trimmed.starts_with(prefix) {
            let sig = trimmed
                .split('{')
                .next()
                .unwrap_or(trimmed)
                .trim()
                .trim_end_matches(';')
                .to_string();
            return Some((kind, sig));
        }
    }
    None
}

fn collect_protected_paths(extra: &[String]) -> Vec<String> {
    let mut paths: Vec<String> = DEFAULT_PROTECTED_PATHS.iter().map(|s| (*s).to_string()).collect();
    for p in extra {
        if !p.is_empty() && !paths.iter().any(|existing| existing == p) {
            paths.push(p.clone());
        }
    }
    paths
}

fn is_read_only_tool(tool_name: &str) -> bool {
    matches!(
        tool_name.to_ascii_lowercase().as_str(),
        "read" | "read_file" | "view" | "grep" | "glob" | "search"
    )
}

fn path_hits_protected(candidate: &str, protected: &[String]) -> bool {
    let clean = candidate.trim_end_matches('/');
    protected.iter().any(|prot| {
        let p = prot.trim_end_matches('/');
        if p.starts_with('/') {
            clean == p || clean.starts_with(&format!("{p}/"))
        } else {
            clean == p || clean.ends_with(&format!("/{p}")) || clean.contains(&format!("/{p}/")) || clean.contains(p)
        }
    })
}

fn detect_cli_secret_exposure(cmd: &str) -> Option<String> {
    if contains_prefixed_secret(cmd, "sk-", 10) {
        return Some("blocked potential API key literal ('sk-...') in CLI command".to_string());
    }
    if contains_prefixed_secret(cmd, "ghp_", 10) {
        return Some("blocked potential GitHub token literal ('ghp_...') in CLI command".to_string());
    }
    if contains_bearer_token(cmd) {
        return Some("blocked literal 'Bearer <token>' in CLI command".to_string());
    }
    for env_key in ["GITHUB_TOKEN=", "ALTPAY_INTERNAL_TOKEN="] {
        if let Some(idx) = cmd.find(env_key) {
            let after = &cmd[idx + env_key.len()..];
            let val = after
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_matches(|c| c == '\'' || c == '"');
            if !val.is_empty() && !val.starts_with('$') && !val.starts_with("[REDACTED") {
                return Some(format!("blocked literal secret assignment '{env_key}...' in CLI argv"));
            }
        }
    }

    let tokens = tokenize_shell(cmd);
    for (i, tok) in tokens.iter().enumerate() {
        let kv = if let Some(rest) = tok.strip_prefix("--from-literal=") {
            Some(rest)
        } else if tok == "--from-literal" {
            tokens.get(i + 1).map(String::as_str)
        } else {
            None
        };
        if let Some(pair) = kv {
            if let Some((k, v)) = pair.split_once('=') {
                let kl = k.to_ascii_lowercase();
                let is_sensitive = ["token", "secret", "password", "passwd", "api_key", "apikey", "key"]
                    .iter()
                    .any(|w| kl.contains(w));
                if is_sensitive && !v.is_empty() && !v.starts_with('$') {
                    return Some(format!("blocked secret literal passed via --from-literal for '{k}'"));
                }
            }
        }
    }
    None
}

fn contains_prefixed_secret(s: &str, prefix: &str, min_tail: usize) -> bool {
    let mut rest = s;
    while let Some(pos) = rest.find(prefix) {
        let after = &rest[pos + prefix.len()..];
        let count = after
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .count();
        if count >= min_tail {
            return true;
        }
        rest = after;
    }
    false
}

fn contains_bearer_token(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    let mut rest = lower.as_str();
    let mut orig_rest = s;
    while let Some(pos) = rest.find("bearer ") {
        let after_orig = &orig_rest[pos + 7..].trim_start();
        let tok: String = after_orig
            .chars()
            .take_while(|c| !c.is_whitespace() && *c != '"' && *c != '\'')
            .collect();
        if tok.len() >= 8 && !tok.starts_with('$') && !tok.starts_with("[REDACTED") {
            return true;
        }
        rest = &rest[pos + 7..];
        orig_rest = &orig_rest[pos + 7..];
    }
    false
}

fn split_shell_segments(cmd: &str) -> Vec<String> {
    let mut segments = Vec::new();
    let mut cur = String::new();
    let mut chars = cmd.chars().peekable();
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;

    while let Some(ch) = chars.next() {
        if escaped {
            cur.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' && !in_single {
            cur.push(ch);
            escaped = true;
            continue;
        }
        if ch == '\'' && !in_double {
            in_single = !in_single;
            cur.push(ch);
            continue;
        }
        if ch == '"' && !in_single {
            in_double = !in_double;
            cur.push(ch);
            continue;
        }
        if !in_single && !in_double {
            match ch {
                ';' | '\n' => {
                    push_segment(&mut segments, &mut cur);
                    continue;
                }
                '&' if chars.peek() == Some(&'&') => {
                    chars.next();
                    push_segment(&mut segments, &mut cur);
                    continue;
                }
                '|' => {
                    if chars.peek() == Some(&'|') {
                        chars.next();
                    }
                    push_segment(&mut segments, &mut cur);
                    continue;
                }
                _ => {}
            }
        }
        cur.push(ch);
    }
    push_segment(&mut segments, &mut cur);
    segments
}

fn push_segment(segments: &mut Vec<String>, cur: &mut String) {
    let trimmed = cur
        .trim()
        .trim_start_matches('(')
        .trim_end_matches(')')
        .trim();
    if !trimmed.is_empty() {
        segments.push(trimmed.to_string());
    }
    cur.clear();
}

fn tokenize_shell(seg: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut cur = String::new();
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;
    let mut had_token = false;

    for ch in seg.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
            had_token = true;
            continue;
        }
        if ch == '\\' && !in_single {
            escaped = true;
            had_token = true;
            continue;
        }
        if ch == '\'' && !in_double {
            in_single = !in_single;
            had_token = true;
            continue;
        }
        if ch == '"' && !in_single {
            in_double = !in_double;
            had_token = true;
            continue;
        }
        if !in_single && !in_double && ch.is_whitespace() {
            if had_token || !cur.is_empty() {
                tokens.push(std::mem::take(&mut cur));
                had_token = false;
            }
            continue;
        }
        cur.push(ch);
        had_token = true;
    }
    if had_token || !cur.is_empty() {
        tokens.push(cur);
    }
    tokens
}

fn find_command_head(tokens: &[String]) -> Option<(usize, &str)> {
    for (idx, tok) in tokens.iter().enumerate() {
        let t = tok.as_str();
        if matches!(t, "do" | "then" | "else" | "elif" | "if" | "!" | "{" | "env" | "command") {
            continue;
        }
        if is_env_assignment(t) {
            continue;
        }
        let base = t.rsplit('/').next().unwrap_or(t);
        return Some((idx, base));
    }
    None
}

fn is_env_assignment(tok: &str) -> bool {
    let Some((k, _)) = tok.split_once('=') else {
        return false;
    };
    !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn is_sleep_polling_loop(segments: &[String]) -> bool {
    let mut has_loop = false;
    let mut has_sleep = false;

    for seg in segments {
        let tokens = tokenize_shell(seg);
        if let Some(first) = tokens.first() {
            if matches!(first.as_str(), "while" | "until" | "for") {
                has_loop = true;
            }
        }
        if let Some((_, cmd_name)) = find_command_head(&tokens) {
            if cmd_name == "sleep" {
                has_sleep = true;
            }
        }
        if tokens.iter().any(|t| t == "while" || t == "until") && tokens.iter().any(|t| t == "sleep")
        {
            return true;
        }
    }

    has_loop && has_sleep
}

fn check_git_segment(args: &[String], protected: &[String]) -> Option<HookDecision> {
    let mut i = 0;
    let mut repo_dir: Option<&str> = None;
    let mut subcmd_idx: Option<usize> = None;

    while i < args.len() {
        let arg = args[i].as_str();
        if arg == "-C" {
            if let Some(dir) = args.get(i + 1) {
                repo_dir = Some(dir.as_str());
                i += 2;
                continue;
            }
        } else if let Some(dir) = arg.strip_prefix("-C") {
            if !dir.is_empty() {
                repo_dir = Some(dir);
                i += 1;
                continue;
            }
        } else if let Some(dir) = arg.strip_prefix("--git-dir=") {
            repo_dir = Some(dir);
            i += 1;
            continue;
        } else if let Some(dir) = arg.strip_prefix("--work-tree=") {
            repo_dir = Some(dir);
            i += 1;
            continue;
        } else if matches!(
            arg,
            "-c" | "--git-dir" | "--work-tree" | "--namespace" | "--super-prefix" | "--config-env" | "--exec-path"
        ) {
            i += 2;
            continue;
        } else if arg.starts_with('-') {
            i += 1;
            continue;
        }
        subcmd_idx = Some(i);
        break;
    }

    let idx = subcmd_idx?;
    let subcmd = args[idx].as_str();
    let rest = &args[idx + 1..];

    if let Some(dir) = repo_dir {
        if path_hits_protected(dir, protected) && !is_read_only_git_subcmd(subcmd, rest) {
            return Some(HookDecision::deny(
                "HG-BRONZE-READONLY",
                format!("blocked mutating git subcommand '{subcmd}' on protected Bronze repo '{dir}'"),
                "Create a detached worktree outside Bronze (`git -C <bronze> worktree add --detach /tmp/...`).",
            ));
        }
    }

    if matches!(subcmd, "commit" | "push" | "merge") {
        let mut skip_next = false;
        for arg in rest {
            if skip_next {
                skip_next = false;
                continue;
            }
            let a = arg.as_str();
            if a == "--" {
                break;
            }
            if subcmd == "commit"
                && matches!(a, "-m" | "-F" | "-C" | "-c" | "-t" | "-S" | "--message" | "--file")
            {
                skip_next = true;
                continue;
            }
            if a == "--no-verify" {
                return Some(HookDecision::deny(
                    "HG-NO-VERIFY-BYPASS",
                    format!("blocked 'git {subcmd} --no-verify' harness gate bypass"),
                    "Fix the failing hook or verification issue instead of bypassing with --no-verify.",
                ));
            }
            if subcmd == "commit"
                && a.starts_with('-')
                && !a.starts_with("--")
                && a[1..].contains('n')
            {
                return Some(HookDecision::deny(
                    "HG-NO-VERIFY-BYPASS",
                    format!("blocked 'git commit {a}' (--no-verify) harness gate bypass"),
                    "Remove -n/--no-verify and pass the harness gates cleanly.",
                ));
            }
        }
    }

    None
}

fn is_read_only_git_subcmd(subcmd: &str, rest: &[String]) -> bool {
    if matches!(
        subcmd,
        "status" | "log" | "diff" | "show" | "branch" | "rev-parse" | "ls-files" | "grep" | "describe" | "tag"
    ) {
        return !(subcmd == "tag" && rest.iter().any(|a| a == "-d" || !a.starts_with('-')));
    }
    if subcmd == "worktree" {
        return matches!(
            rest.first().map(String::as_str),
            Some("list" | "add" | "remove" | "prune")
        );
    }
    false
}

fn check_protected_shell_mutation(
    cmd_name: &str,
    tokens: &[String],
    protected: &[String],
) -> Option<HookDecision> {
    let touches_protected = tokens.iter().any(|t| {
        let candidate = t
            .trim_start_matches('>')
            .trim_start_matches('<')
            .trim_matches(|c| c == '\'' || c == '"');
        !candidate.is_empty() && path_hits_protected(candidate, protected)
    });
    if !touches_protected {
        return None;
    }

    if cmd_name == "git" {
        return None;
    }

    let has_redirect_to_protected = tokens.windows(2).any(|w| {
        (w[0] == ">" || w[0] == ">>" || w[0] == ">|") && path_hits_protected(&w[1], protected)
    }) || tokens
        .iter()
        .any(|t| t.starts_with('>') && path_hits_protected(t.trim_start_matches('>'), protected));

    if has_redirect_to_protected {
        return Some(HookDecision::deny(
            "HG-BRONZE-READONLY",
            format!("blocked shell output redirection to protected Bronze path in '{cmd_name}'"),
            "External Bronze paths are strictly read-only; redirect outputs to .storage/ or /tmp/.",
        ));
    }

    let is_ro_cmd = match cmd_name {
        "ls" | "cat" | "head" | "tail" | "grep" | "rg" | "wc" | "stat" | "file" | "test" | "[" => {
            true
        }
        "sed" => !tokens.iter().any(|t| t == "-i" || t.starts_with("-i")),
        "find" => !tokens
            .iter()
            .any(|t| t == "-delete" || t == "-exec" || t == "-execdir"),
        "sqlite3" => tokens
            .iter()
            .any(|t| t == "-readonly" || t.contains("mode=ro")),
        _ => false,
    };

    if is_ro_cmd {
        None
    } else {
        Some(HookDecision::deny(
            "HG-BRONZE-READONLY",
            format!("blocked potentially mutating command '{cmd_name}' on protected Bronze path"),
            "External Bronze sources are strictly READ-ONLY; operate only on isolated worktrees or .storage/.",
        ))
    }
}

fn slugs_match(discovered_slug: &str, failed_slug: &str) -> bool {
    let norm = |s: &str| {
        s.trim()
            .to_ascii_lowercase()
            .replace(':', "-")
    };
    let d = norm(discovered_slug);
    let f = norm(failed_slug);
    !f.is_empty() && (d == f || d.ends_with(&format!("/{f}")))
}

fn is_hy4(m: &DiscoveredModel) -> bool {
    m.cost_tier == 0 && m.slug.to_ascii_lowercase().contains("hy4")
}

fn is_cloud_free(m: &DiscoveredModel) -> bool {
    m.cost_tier == 0 && m.provider != "ollama" && m.slug.to_ascii_lowercase().contains("-free")
}

fn hy4_provider_rank(m: &DiscoveredModel) -> u8 {
    match m.provider.as_str() {
        "cent-ai" => 3,
        "opencode" => 2,
        "opencode-go" => 1,
        _ => 0,
    }
}

fn compare_models_for_pool(
    pool: ModelPool,
    a: &DiscoveredModel,
    b: &DiscoveredModel,
) -> Ordering {
    match pool {
        ModelPool::FrontierReasoner | ModelPool::ArchReviewer => b
            .capability_tier
            .cmp(&a.capability_tier)
            .then_with(|| b.context_window.cmp(&a.context_window))
            .then_with(|| a.cost_tier.cmp(&b.cost_tier))
            .then_with(|| a.slug.cmp(&b.slug)),
        ModelPool::BulkCoder => {
            let a_capable = a.capability_tier >= 2;
            let b_capable = b.capability_tier >= 2;
            b_capable
                .cmp(&a_capable)
                .then_with(|| a.cost_tier.cmp(&b.cost_tier))
                .then_with(|| is_hy4(b).cmp(&is_hy4(a)))
                .then_with(|| {
                    b.hit_rate_bps
                        .unwrap_or(0)
                        .cmp(&a.hit_rate_bps.unwrap_or(0))
                })
                .then_with(|| hy4_provider_rank(b).cmp(&hy4_provider_rank(a)))
                .then_with(|| is_cloud_free(b).cmp(&is_cloud_free(a)))
                .then_with(|| b.capability_tier.cmp(&a.capability_tier))
                .then_with(|| b.context_window.cmp(&a.context_window))
                .then_with(|| a.slug.cmp(&b.slug))
        }
        ModelPool::FastScout => a
            .cost_tier
            .cmp(&b.cost_tier)
            .then_with(|| b.capability_tier.cmp(&a.capability_tier))
            .then_with(|| b.context_window.cmp(&a.context_window))
            .then_with(|| a.slug.cmp(&b.slug)),
    }
}

fn normalize_failure_signature(sig: &str) -> String {
    let mut out = String::with_capacity(sig.len().min(160));
    let mut last_was_digit = false;
    for ch in sig.split_whitespace().collect::<Vec<_>>().join(" ").chars() {
        if out.len() >= 160 {
            break;
        }
        let lc = ch.to_ascii_lowercase();
        if lc.is_ascii_digit() {
            if !last_was_digit {
                out.push('#');
                last_was_digit = true;
            }
        } else {
            last_was_digit = false;
            out.push(lc);
        }
    }
    out
}

fn floor_utf8_prefix(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut end = max_bytes;
    while end > 0 && !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

fn ceil_utf8_suffix(s: &str, max_bytes: usize) -> &str {
    if s.len() <= max_bytes {
        return s;
    }
    let mut start = s.len().saturating_sub(max_bytes);
    while start < s.len() && !s.is_char_boundary(start) {
        start += 1;
    }
    &s[start..]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bash(cmd: &str) -> PreToolInput {
        PreToolInput {
            tool_name: "Bash".to_string(),
            command: Some(cmd.to_string()),
            target_path: None,
            protected_paths: Vec::new(),
        }
    }

    #[test]
    fn test_pre_tool_use_shell_segmentation_and_real_alti_regressions() {
        // Real alti false positives that must ALLOW (exit 0)
        assert_eq!(evaluate_pre_tool_use(&bash("git log -n 3")).decision, Decision::Allow);
        assert_eq!(
            evaluate_pre_tool_use(&bash("git status && sed -n 1,5p Cargo.toml")).decision,
            Decision::Allow
        );
        assert_eq!(evaluate_pre_tool_use(&bash("pytest -n auto")).decision, Decision::Allow);
        assert_eq!(
            evaluate_pre_tool_use(&bash(
                "git -C /Users/shibuka/orca/workspaces/alti/grouper status --porcelain"
            ))
            .decision,
            Decision::Allow
        );
        assert_eq!(
            evaluate_pre_tool_use(&bash(
                "git -C /Users/shibuka/orca/workspaces/alti/grouper worktree add --detach /tmp/alti-mvp1-smoke HEAD"
            ))
            .decision,
            Decision::Allow
        );
        assert_eq!(
            evaluate_pre_tool_use(&bash("git commit -m 'fix -n flag docs'")).decision,
            Decision::Allow
        );

        // Real violations that must DENY (exit 2)
        for bad_cmd in [
            "git commit -n -m 'wip'",
            "git status && git commit --no-verify -m 'bypass'",
            "git push --no-verify origin main",
            "kubectl create secret generic app --from-literal=GITHUB_TOKEN=ghp_1234567890abcdef",
            "curl -H 'Authorization: Bearer sk-abc1234567890def' https://example.com",
            "while true; do sleep 5; done",
            "rm -rf /Users/shibuka/orca/workspaces/alti/grouper/foo",
            "git -C /Users/shibuka/orca/workspaces/alti/grouper commit -m 'mutate bronze'",
        ] {
            let res = evaluate_pre_tool_use(&bash(bad_cmd));
            assert_eq!(res.decision, Decision::Deny, "expected Deny for: {bad_cmd}");
            assert_eq!(res.exit_code, 2, "expected exit 2 for: {bad_cmd}");
        }

        let edit_bronze = PreToolInput {
            tool_name: "Write".to_string(),
            command: None,
            target_path: Some("/Users/shibuka/orca/workspaces/alti/grouper/README.md".to_string()),
            protected_paths: Vec::new(),
        };
        assert_eq!(evaluate_pre_tool_use(&edit_bronze).decision, Decision::Deny);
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

        let d3 = update_circuit_breaker(&mut state, Some("error at line 105: exit code 1"));
        assert_eq!(d3.decision, Decision::Deny);
        assert_eq!(d3.exit_code, 2);
        assert_eq!(state.consecutive_failures, 3);
        assert_eq!(state.total_denies, 1);

        let reset = update_circuit_breaker(&mut state, None);
        assert_eq!(reset.decision, Decision::Allow);
        assert_eq!(state.consecutive_failures, 0);
        assert!(state.last_failure_signature.is_none());
    }

    #[test]
    fn test_stop_gate_fail_closed_invariants() {
        let valid_hash = "blake3:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let base_receipt = EvidenceReceipt {
            receipt_id: "rcpt-1".to_string(),
            git_sha: "985404b".to_string(),
            working_tree_hash: valid_hash.to_string(),
            receipt_hash: valid_hash.to_string(),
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
        };

        assert_eq!(
            evaluate_stop_gate(Some(&base_receipt), valid_hash, 600, 1200).decision,
            Decision::Allow
        );

        assert_eq!(
            evaluate_stop_gate(None, valid_hash, 600, 1200).exit_code,
            2
        );

        let mut fail_verdict = base_receipt.clone();
        fail_verdict.verdict = "FAIL".to_string();
        assert_eq!(
            evaluate_stop_gate(Some(&fail_verdict), valid_hash, 600, 1200).exit_code,
            2
        );

        let mut zero_tests = base_receipt.clone();
        zero_tests.tests_run = 0;
        zero_tests.tests_passed = 0;
        assert_eq!(
            evaluate_stop_gate(Some(&zero_tests), valid_hash, 600, 1200).exit_code,
            2
        );

        assert_eq!(
            evaluate_stop_gate(
                Some(&base_receipt),
                "blake3:ffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffffff",
                600,
                1200
            )
            .exit_code,
            2
        );

        assert_eq!(
            evaluate_stop_gate(Some(&base_receipt), valid_hash, 600, 2000).exit_code,
            2
        );
    }

    #[test]
    fn test_select_model_route_filters_failed_and_404_slugs() {
        let models = vec![
            DiscoveredModel {
                provider: "cent-ai".to_string(),
                slug: "cent-ai/deepseek-v4.1-flash-free".to_string(),
                available: true,
                is_deprecated: false,
                status_code: Some(404),
                capability_tier: 3,
                cost_tier: 0,
                context_window: 128_000,
                hit_rate_bps: None,
            },
            DiscoveredModel {
                provider: "cent-ai".to_string(),
                slug: "cent-ai/hy4-flash-free".to_string(),
                available: true,
                is_deprecated: false,
                status_code: Some(200),
                capability_tier: 2,
                cost_tier: 0,
                context_window: 128_000,
                hit_rate_bps: None,
            },
            DiscoveredModel {
                provider: "anthropic".to_string(),
                slug: "anthropic/opus-tier".to_string(),
                available: true,
                is_deprecated: false,
                status_code: Some(200),
                capability_tier: 5,
                cost_tier: 4,
                context_window: 200_000,
                hit_rate_bps: None,
            },
            DiscoveredModel {
                provider: "openai".to_string(),
                slug: "openai/codex-tier".to_string(),
                available: true,
                is_deprecated: false,
                status_code: Some(200),
                capability_tier: 4,
                cost_tier: 3,
                context_window: 256_000,
                hit_rate_bps: None,
            },
        ];

        let failed = vec!["deepseek-v4.1-flash:free".to_string()];
        let res_frontier = select_model_route(ModelPool::FrontierReasoner, &models, &failed);
        assert!(res_frontier.is_ok());
        if let Ok(sel) = res_frontier {
            assert_eq!(sel.primary, "anthropic/opus-tier");
            assert_eq!(sel.fallback.as_deref(), Some("openai/codex-tier"));
            assert_eq!(sel.candidates_considered, 3);
        }

        let res_bulk = select_model_route(ModelPool::BulkCoder, &models, &failed);
        assert!(res_bulk.is_ok());
        if let Ok(sel) = res_bulk {
            assert_eq!(sel.primary, "cent-ai/hy4-flash-free");
        }

        let all_failed = vec![
            "cent-ai/hy4-flash-free".to_string(),
            "anthropic/opus-tier".to_string(),
            "openai/codex-tier".to_string(),
        ];
        assert_eq!(
            select_model_route(ModelPool::FastScout, &models, &all_failed),
            Err(RouteError::NoHealthyModel {
                pool: ModelPool::FastScout
            })
        );
    }

    #[test]
    fn test_bulk_coder_prioritizes_hy4_flash_free_and_hit_rate_bps() {
        let models = vec![
            DiscoveredModel {
                provider: "ollama".to_string(),
                slug: "ollama/deepseek-coder-v2:16b".to_string(),
                available: true,
                is_deprecated: false,
                status_code: Some(200),
                capability_tier: 3,
                cost_tier: 0,
                context_window: 128_000,
                hit_rate_bps: None,
            },
            DiscoveredModel {
                provider: "opencode".to_string(),
                slug: "opencode/hy4-flash-free".to_string(),
                available: true,
                is_deprecated: false,
                status_code: Some(200),
                capability_tier: 3,
                cost_tier: 0,
                context_window: 128_000,
                hit_rate_bps: None,
            },
            DiscoveredModel {
                provider: "cent-ai".to_string(),
                slug: "cent-ai/hy4-flash-free".to_string(),
                available: true,
                is_deprecated: false,
                status_code: Some(200),
                capability_tier: 3,
                cost_tier: 0,
                context_window: 128_000,
                hit_rate_bps: Some(8489),
            },
        ];

        let sel = select_model_route(ModelPool::BulkCoder, &models, &[]);
        assert!(sel.is_ok());
        if let Ok(sel) = sel {
            assert_eq!(sel.primary, "cent-ai/hy4-flash-free");
            assert_eq!(sel.fallback.as_deref(), Some("opencode/hy4-flash-free"));
        }

        // A higher hit_rate_bps wins when both are hy4 from the same provider tier.
        let mut tie = models.clone();
        tie[1].hit_rate_bps = Some(9000);
        let sel2 = select_model_route(ModelPool::BulkCoder, &tie, &[]);
        assert!(sel2.is_ok());
        if let Ok(sel2) = sel2 {
            assert_eq!(sel2.primary, "opencode/hy4-flash-free");
        }
    }

    #[test]
    fn test_evaluate_escalation_policy_is_strictly_escalate_only_and_curation_hotspot() {
        assert_eq!(
            evaluate_escalation_policy(ModelPool::FastScout, 2, 0, false),
            ModelPool::BulkCoder
        );
        assert_eq!(
            evaluate_escalation_policy(ModelPool::FastScout, 0, 7, false),
            ModelPool::BulkCoder
        );
        assert_eq!(
            evaluate_escalation_policy(ModelPool::FastScout, 0, 0, true),
            ModelPool::BulkCoder
        );
        assert_eq!(
            evaluate_escalation_policy(ModelPool::BulkCoder, 2, 0, false),
            ModelPool::FrontierReasoner
        );
        assert_eq!(
            evaluate_escalation_policy(ModelPool::BulkCoder, 0, 7, false),
            ModelPool::FrontierReasoner
        );
        assert_eq!(
            evaluate_escalation_policy(ModelPool::BulkCoder, 0, 0, true),
            ModelPool::FrontierReasoner
        );
        assert_eq!(
            evaluate_escalation_policy(ModelPool::FastScout, 1, 6, false),
            ModelPool::FastScout
        );
        assert_eq!(
            evaluate_escalation_policy(ModelPool::FrontierReasoner, 9, 99, true),
            ModelPool::FrontierReasoner
        );
        assert_eq!(
            evaluate_escalation_policy(ModelPool::ArchReviewer, 9, 99, true),
            ModelPool::ArchReviewer
        );

        assert_eq!(
            evaluate_curation_hotspot(100, 0, 100).decision,
            Decision::Deny
        );
        assert_eq!(
            evaluate_curation_hotspot(0, 10, 100).decision,
            Decision::Deny
        );
        assert_eq!(
            evaluate_curation_hotspot(0, 0, 801).decision,
            Decision::Deny
        );
        assert_eq!(
            evaluate_curation_hotspot(99, 9, 800).decision,
            Decision::Allow
        );
    }

    #[test]
    fn test_format_verify_output_silent_pass_and_4kb_fail_cap() {
        let hash = "blake3:abcdef0123456789abcdef0123456789abcdef0123456789abcdef0123456789";
        assert_eq!(format_verify_output(true, "very long ok log", hash), "PASS [blake3:abcdef012345]");

        let mut big_err = String::from("HEAD_ERROR: test_invariant failed\n");
        big_err.push_str(&"x".repeat(20_000));
        big_err.push_str("\nTAIL_CAUSE: assertion failed at line 88");

        let formatted = format_verify_output(false, &big_err, hash);
        assert!(formatted.len() <= MAX_FAIL_OUTPUT_BYTES);
        assert!(formatted.starts_with("FAIL [blake3:abcdef012345]"));
        assert!(formatted.contains("HEAD_ERROR: test_invariant failed"));
        assert!(formatted.contains("TAIL_CAUSE: assertion failed at line 88"));
    }

    #[test]
    fn test_slop_ratchet_enforces_claude_budget_crate_limit_and_suppressions() {
        let base = SlopMetrics {
            claude_md_lines: 30,
            suppression_count: 1,
            max_file_lines: 400,
            crate_count: 2,
        };
        assert_eq!(evaluate_slop_ratchet(&base, Some(&base)).decision, Decision::Allow);

        let mut too_long = base.clone();
        too_long.claude_md_lines = 81;
        assert_eq!(evaluate_slop_ratchet(&too_long, Some(&base)).exit_code, 2);

        let mut crate_bloat = base.clone();
        crate_bloat.crate_count = 3;
        assert_eq!(evaluate_slop_ratchet(&crate_bloat, Some(&base)).exit_code, 2);

        let mut more_suppressions = base.clone();
        more_suppressions.suppression_count = 2;
        assert_eq!(evaluate_slop_ratchet(&more_suppressions, Some(&base)).exit_code, 2);
    }

    #[test]
    fn test_layer_verifiers_etl_and_ui_api_surface() {
        // Real alti ratio: 1 quarantine out of 2140 bronze = 4.67 bps <= 100 bps
        let healthy_etl = EtlLayerMetrics {
            bronze_rows: 2140,
            silver_rows: 2139,
            quarantine_rows: 1,
            unredacted_leaks: 0,
            max_quarantine_bps: 100,
        };
        assert_eq!(evaluate_etl_layer(&healthy_etl).decision, Decision::Allow);

        let broken_conservation = EtlLayerMetrics {
            silver_rows: 2138,
            ..healthy_etl.clone()
        };
        assert_eq!(evaluate_etl_layer(&broken_conservation).exit_code, 2);

        let leak_etl = EtlLayerMetrics {
            unredacted_leaks: 1,
            ..healthy_etl.clone()
        };
        assert_eq!(evaluate_etl_layer(&leak_etl).exit_code, 2);

        let high_quarantine = EtlLayerMetrics {
            silver_rows: 2100,
            quarantine_rows: 40,
            ..healthy_etl
        };
        assert_eq!(evaluate_etl_layer(&high_quarantine).exit_code, 2);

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
    }

    #[test]
    fn test_extract_public_symbols_across_rust_python_and_ts() {
        let rs = "fn private_fn() {}\npub struct Config {\n    pub x: u32,\n}\npub fn run(a: u32) -> bool {\n    true\n}\n";
        let rs_syms = extract_public_symbols("src/lib.rs", rs);
        assert_eq!(rs_syms.len(), 2);
        assert_eq!(rs_syms[0].line, 2);
        assert_eq!(rs_syms[0].signature, "pub struct Config");
        assert_eq!(rs_syms[1].line, 5);
        assert_eq!(rs_syms[1].signature, "pub fn run(a: u32) -> bool");

        let py = "def _helper():\n    pass\nclass Engine:\n    def run(self):\n        pass\n";
        let py_syms = extract_public_symbols("mod.py", py);
        assert_eq!(py_syms.len(), 2);
        assert_eq!(py_syms[0].kind, "class");
        assert_eq!(py_syms[1].kind, "fn");

        let ts = "const internal = 1;\nexport interface Opts {\n  a: string;\n}\nexport function boot(dir: string) {\n}\n";
        let ts_syms = extract_public_symbols("plugin.ts", ts);
        assert_eq!(ts_syms.len(), 2);
        assert_eq!(ts_syms[0].signature, "export interface Opts");
        assert_eq!(ts_syms[1].signature, "export function boot(dir: string)");
    }
}
