//! Fail-closed verification, anti-slop ratchet, ETL layer checks, UI/API surface
//! inspection, and pure public-symbol extraction (Rust/Python/TypeScript).

use crate::hooks::tokenize_shell;
use crate::{
    EtlLayerMetrics, HookDecision, LanguagePack, SlopBudget, SlopMetrics, SymbolSignature,
    MAX_FAIL_OUTPUT_BYTES, SLOP_METRICS_VERSION,
};
use serde_json::{Map, Value};

/// Detect literal secrets/PII exposed in CLI argv or UI/API payload content.
pub(crate) fn detect_cli_secret_exposure(cmd: &str) -> Option<String> {
    if contains_prefixed_secret(cmd, "sk-", 10) {
        return Some("blocked potential API key literal ('sk-...') in CLI command".to_string());
    }
    if contains_prefixed_secret(cmd, "ghp_", 10) {
        return Some(
            "blocked potential GitHub token literal ('ghp_...') in CLI command".to_string(),
        );
    }
    if contains_prefixed_secret(cmd, "nvapi-", 10) {
        return Some(
            "blocked potential NVIDIA API key literal ('nvapi-...') in CLI command".to_string(),
        );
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
                return Some(format!(
                    "blocked literal secret assignment '{env_key}...' in CLI argv"
                ));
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
                let is_sensitive = [
                    "token", "secret", "password", "passwd", "api_key", "apikey", "key",
                ]
                .iter()
                .any(|w| kl.contains(w));
                if is_sensitive && !v.is_empty() && !v.starts_with('$') {
                    return Some(format!(
                        "blocked secret literal passed via --from-literal for '{k}'"
                    ));
                }
            }
        }
    }
    None
}

fn contains_prefixed_secret(s: &str, prefix: &str, min_tail: usize) -> bool {
    let bytes = s.as_bytes();
    let mut pos = 0;
    while let Some(offset) = s[pos..].find(prefix) {
        let at = pos + offset;
        let word_start = match at.checked_sub(1).map(|i| bytes[i]) {
            None => true,
            Some(b) => !b.is_ascii_alphanumeric() && b != b'_' && b != b'-',
        };
        let tail = &s[at + prefix.len()..];
        let count = tail
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .count();
        if word_start && count >= min_tail {
            return true;
        }
        pos = at + prefix.len();
    }
    false
}

fn contains_bearer_token(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    let (mut rest, mut orig_rest) = (lower.as_str(), s);
    while let Some(pos) = rest.find("bearer ") {
        let after_orig = &orig_rest[pos + 7..].trim_start();
        let tok: String = after_orig
            .chars()
            .take_while(|c| !c.is_whitespace() && *c != '"' && *c != '\'')
            .collect();
        if tok.len() >= 8
            && !tok.starts_with(['$', '{', '<', '['])
            && !tok.starts_with("[REDACTED")
            && tok.chars().any(|c| {
                c.is_ascii_digit()
                    || c.is_ascii_uppercase()
                    || matches!(c, '_' | '-' | '.' | '/' | '+' | '=')
            })
        {
            return true;
        }
        rest = &rest[pos + 7..];
        orig_rest = &orig_rest[pos + 7..];
    }
    false
}

/// Format a bounded, hash-stamped verification verdict. Failure output is
/// truncated to `MAX_FAIL_OUTPUT_BYTES` on UTF-8-safe boundaries.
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

/// Shared test-file predicate for slop scanning and contract test detection.
/// Components named `tests`/`__tests__` and the AC-9 file-name patterns count.
pub fn is_test_path(rel: &str) -> bool {
    let parts: Vec<&str> = rel.split(['/', '\\']).collect();
    if parts
        .iter()
        .any(|p| *p == "tests" || *p == "test" || *p == "__tests__")
    {
        return true;
    }
    let Some(name) = parts.last() else {
        return false;
    };
    if name.starts_with("test_") && name.ends_with(".py") {
        return true;
    }
    if name.ends_with("_test.py")
        || name.ends_with("_tests.rs")
        || name.ends_with("_test.exs")
        || name.ends_with("_test.ex")
    {
        return true;
    }
    for suffix in [".ts", ".tsx", ".js", ".jsx"] {
        if let Some(stem) = name.strip_suffix(suffix) {
            if stem.ends_with(".test") || stem.ends_with(".spec") {
                return true;
            }
        }
    }
    false
}

/// True when a stored baseline was captured under a different scan scope.
/// An empty stored hash means a pre-scope baseline and never counts as a change.
pub fn is_scope_changed(baseline: Option<&SlopMetrics>, current: &SlopMetrics) -> bool {
    baseline.is_some_and(|b| !b.scope_hash.is_empty() && b.scope_hash != current.scope_hash)
}

/// Drift guard: both root files must exist and `CLAUDE.md` must import `@AGENTS.md` exactly.
pub fn evaluate_instruction_files(
    agents: Option<&str>,
    claude: Option<&str>,
) -> Option<HookDecision> {
    match (agents, claude) {
        (Some(_), Some(c)) if !c.lines().any(|l| l.trim_end() == "@AGENTS.md") => {
            Some(HookDecision::deny(
                "HG-RATCHET-INSTRUCTIONS-DRIFT",
                "CLAUDE.md does not import AGENTS.md",
                "Replace CLAUDE.md with the single line @AGENTS.md.",
            ))
        }
        _ => None,
    }
}

/// Fail-closed anti-slop ratchet enforcing CLAUDE.md <= 80 lines, crate_count <= 2,
/// and non-increasing lint/type suppressions vs baseline.
pub fn evaluate_slop_ratchet(
    current: &SlopMetrics,
    baseline: Option<&SlopMetrics>,
) -> HookDecision {
    evaluate_slop_ratchet_with_budget(current, baseline, &SlopBudget::default())
}

/// Anti-slop ratchet parameterized by `SlopBudget` from `harness.yaml`.
pub fn evaluate_slop_ratchet_with_budget(
    current: &SlopMetrics,
    baseline: Option<&SlopMetrics>,
    budget: &SlopBudget,
) -> HookDecision {
    if current.claude_md_lines > budget.claude_md_max_lines {
        return HookDecision::deny(
            "HG-RATCHET-CLAUDE-MD",
            format!(
                "instruction file has {} lines (budget <= {})",
                current.claude_md_lines, budget.claude_md_max_lines
            ),
            "Trim AGENTS.md/CLAUDE.md back within budget; keep details in ARCHITECTURE.md or docs/.",
        );
    }
    if current.crate_count > budget.max_crates {
        return HookDecision::deny(
            "HG-RATCHET-CRATE-BLOAT",
            format!(
                "workspace crate_count={} exceeds limit of {} crates",
                current.crate_count, budget.max_crates
            ),
            "Fold new logic into existing cohesive modules instead of adding crates.",
        );
    }
    if current.max_file_lines > budget.max_file_lines {
        return HookDecision::deny(
            "HG-RATCHET-FILE-LINES",
            format!(
                "max_file_lines={} exceeds budget {}",
                current.max_file_lines, budget.max_file_lines
            ),
            "Split oversized file into cohesive submodules within budget.",
        );
    }
    // A changed scan scope re-ratifies instead of comparing metrics: the new
    // scope legitimately changes every count. Hard caps above still deny.
    if is_scope_changed(baseline, current) {
        return HookDecision::allow(
            "HG-RATCHET-REBASE",
            "slop scan scope changed; baseline re-ratified",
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
        // New structural metrics are only enforced once the baseline opts in via
        // `metrics_version`. Legacy (version 0) baselines are never denied here.
        if base.metrics_version >= SLOP_METRICS_VERSION {
            if current.max_function_lines > base.max_function_lines {
                return HookDecision::deny(
                    "HG-RATCHET-FUNCTION-LINES",
                    format!(
                        "max_function_lines increased from {} to {}",
                        base.max_function_lines, current.max_function_lines
                    ),
                    "Split the oversized function into smaller cohesive helpers.",
                );
            }
            if current.max_nesting_depth > base.max_nesting_depth {
                return HookDecision::deny(
                    "HG-RATCHET-NESTING",
                    format!(
                        "max_nesting_depth increased from {} to {}",
                        base.max_nesting_depth, current.max_nesting_depth
                    ),
                    "Flatten deep nesting by extracting guards or early returns.",
                );
            }
            if current.duplicate_blocks > base.duplicate_blocks {
                return HookDecision::deny(
                    "HG-RATCHET-DUPLICATE-BLOCKS",
                    format!(
                        "duplicate_blocks increased from {} to {}",
                        base.duplicate_blocks, current.duplicate_blocks
                    ),
                    "Extract the duplicated block into a shared helper or constant.",
                );
            }
            if current.comment_slop > base.comment_slop {
                return HookDecision::deny(
                    "HG-RATCHET-COMMENT-SLOP",
                    format!(
                        "comment_slop rose from {} to {}",
                        base.comment_slop, current.comment_slop
                    ),
                    "Remove banner, step-narration, decorative emoji, vague TODO and end-marker comments.",
                );
            }
        }
    }
    HookDecision::allow("HG-RATCHET-OK", "anti-slop ratchet invariants satisfied")
}

/// Pure staleness check for a slop baseline's scanned-source tree hash.
/// An empty baseline hash is treated as "not stale" for backwards compatibility
/// with baselines written before `tree_hash` existed.
pub fn is_stale_tree(baseline_tree_hash: &str, current_tree_hash: &str) -> bool {
    !baseline_tree_hash.is_empty() && baseline_tree_hash != current_tree_hash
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
            format!(
                "detected {} unredacted secret/PII leaks in ETL outputs",
                metrics.unredacted_leaks
            ),
            "Run mandatory redaction across Silver, Quarantine, and Gold before publishing.",
        );
    }
    if metrics.quarantine_rows.saturating_mul(10_000)
        > metrics
            .bronze_rows
            .saturating_mul(metrics.max_quarantine_bps)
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
    HookDecision::allow(
        "HG-LAYER-ETL-OK",
        "ETL conservation, redaction, and quarantine bps verified",
    )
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

/// Fail-closed validation of a language pack: all fields must be present and non-empty.
pub fn validate_language_pack(pack: &LanguagePack) -> HookDecision {
    let valid = !pack.language.trim().is_empty()
        && !pack.extensions.is_empty()
        && !pack.verify_commands.is_empty()
        && !pack.symbol_prefixes.is_empty()
        && !pack.suppression_markers.is_empty();
    if valid {
        HookDecision::allow(
            "HG-PACK-OK",
            format!("language pack '{}' is valid", pack.language),
        )
    } else {
        HookDecision::deny(
            "HG-PACK-INVALID",
            format!(
                "language pack '{}' has empty or missing required fields",
                pack.language
            ),
            "Ensure language, extensions, verify_commands, symbol_prefixes and suppression_markers are all non-empty.",
        )
    }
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

/// Pure deterministic symbol map for targeted large-file reads (AC-1).
pub fn build_symbol_map(files: &[(String, String)], max_chars: usize) -> String {
    const KW: &str = " pub export default async fn struct enum trait const class interface type def function let ";
    let mut full = String::from("# Large-file map (hkit, generated)\nBig files below: read only the range you need (`read` with offset/limit) using these symbol lines.\nFormat: `path` (lines): symbol:line …\n\n");
    for (path, src) in files {
        let cap = [40, 10][usize::from(path.contains("tests/") || path.contains(".test."))];
        let it = extract_public_symbols(path, src)
            .into_iter()
            .filter_map(|s| {
                let mut words = s.signature.split_whitespace();
                let t = words.find(|t| !KW.contains(&format!(" {t} ")))?;
                let n = t
                    .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
                    .next()?;
                (n.starts_with(|c: char| c.is_ascii_alphabetic()) && n != "cls" && n != "self")
                    .then(|| format!("{}:{}", n, s.line))
            });
        let syms: Vec<String> = it.take(cap).collect();
        let count = src.lines().count();
        full.push_str(&format!("- `{path}` ({count}): {}\n", syms.join(" ")));
    }
    let p = floor_utf8_prefix(&full, max_chars);
    p.rfind('\n')
        .map_or(String::new(), |i| full[..i + 1].to_string())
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

pub(crate) fn floor_utf8_prefix(s: &str, max_bytes: usize) -> &str {
    &s[..s.floor_char_boundary(max_bytes.min(s.len()))]
}

pub(crate) fn ceil_utf8_suffix(s: &str, max_bytes: usize) -> &str {
    &s[s.ceil_char_boundary(s.len().saturating_sub(max_bytes))..]
}

/// Which canonical contract a structural payload must satisfy (maps 1:1 to the
/// two schemas, both `additionalProperties: false` with closed status enums).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StructKind {
    WorkerResult,
    ValidationVerdict,
}

// Required keys (space-separated) and closed enums as "field:v1|v2" rules.
const WORKER_KEYS: &str = "schema_version task_id role pool model_slug status branch commit_sha \
    files_changed tests_added commands summary blockers";
const VERDICT_KEYS: &str =
    "schema_version task_id gate validator_model verdict findings scope_ok slop_budget_ok evidence_refs";

/// Fail-closed Sans-IO validator: `Ok(())` only when `raw` is an object with
/// exactly the schema's keys (no unknowns), the exact `schema_version`, and
/// closed enum values. Anything else produces `Err`; the CLI maps it to exit 2.
pub fn validate_struct_payload(kind: StructKind, raw: &str) -> Result<(), String> {
    let (keys, version, enums): (&str, &str, &[&str]) = match kind {
        StructKind::WorkerResult => (
            WORKER_KEYS,
            "worker_result/1",
            &[
                "role:orchestrator|implementer|reviewer|vision_judge|curator",
                "pool:frontier_reasoner|arch_reviewer|bulk_coder|fast_scout|vision_judge",
                "status:DONE|PARTIAL|BLOCKED|FAILED",
            ],
        ),
        StructKind::ValidationVerdict => (
            VERDICT_KEYS,
            "validation_verdict/1",
            &["gate:G0|G1|G2", "verdict:PASS|FAIL|NEEDS_CHANGES"],
        ),
    };
    let keys: Vec<&str> = keys.split_whitespace().collect();
    let obj: Map<String, Value> =
        serde_json::from_str(raw).map_err(|e| format!("{kind:?}: invalid JSON object: {e}"))?;
    for key in &keys {
        if !obj.contains_key(*key) {
            return Err(format!("{kind:?}: missing required field '{key}'"));
        }
    }
    if let Some(unknown) = obj.keys().find(|k| !keys.contains(&k.as_str())) {
        return Err(format!("{kind:?}: unknown field '{unknown}'"));
    }
    let s = |key: &str| obj.get(key).and_then(Value::as_str).unwrap_or("");
    if s("schema_version") != version {
        return Err(format!("{kind:?}: invalid schema_version"));
    }
    for rule in enums {
        let (field, allowed) = rule.split_once(':').unwrap_or((rule, ""));
        if !allowed.split('|').any(|v| v == s(field)) {
            return Err(format!("{kind:?}: invalid {field}"));
        }
    }
    Ok(())
}

/// Resolve a contract from a canonical filename and map strict validation to a
/// fail-closed `HookDecision` (`HG-STOP-INVALID-STRUCT` / exit 2 on violation).
/// Sans-IO: callers supply the already-read JSON text.
pub fn validate_struct_decision(filename: &str, raw: &str) -> HookDecision {
    let kind = match filename {
        "worker_result.json" => StructKind::WorkerResult,
        "validation_verdict.json" => StructKind::ValidationVerdict,
        _ => {
            return HookDecision::deny(
                "HG-STOP-INVALID-STRUCT",
                format!("unknown contract '{filename}'"),
                "Expected worker_result.json or validation_verdict.json.",
            )
        }
    };
    match validate_struct_payload(kind, raw) {
        Ok(()) => HookDecision::allow("HG-STOP-STRUCT-OK", format!("valid {filename} payload")),
        Err(e) => HookDecision::deny(
            "HG-STOP-INVALID-STRUCT",
            e,
            "Fix the payload to match the canonical schema (no unknown fields, valid status).",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Decision;
    type Bump = fn(&mut SlopMetrics);

    fn v2_baseline() -> SlopMetrics {
        SlopMetrics {
            claude_md_lines: 30,
            suppression_count: 0,
            max_file_lines: 600,
            crate_count: 2,
            max_function_lines: 60,
            max_nesting_depth: 8,
            duplicate_blocks: 1,
            metrics_version: SLOP_METRICS_VERSION,
            comment_slop: 0,
            tree_hash: String::new(),
            scope_hash: String::new(),
        }
    }

    #[test]
    fn test_new_metrics_deny_with_v2_baseline() {
        let base = v2_baseline();
        let bump: [(Bump, &str); 3] = [
            (|m| m.max_function_lines = 61, "HG-RATCHET-FUNCTION-LINES"),
            (|m| m.max_nesting_depth = 9, "HG-RATCHET-NESTING"),
            (|m| m.duplicate_blocks = 2, "HG-RATCHET-DUPLICATE-BLOCKS"),
        ];
        for (f, rule) in bump {
            let mut cur = base.clone();
            f(&mut cur);
            assert_eq!(evaluate_slop_ratchet(&cur, Some(&base)).rule_id, rule);
        }
    }

    // AH-I002-S09:AC-7 — no deny tells the user to delete the stored baseline.
    #[test]
    fn ratchet_hints_keep_the_baseline() {
        let base = v2_baseline();
        let bump: [Bump; 2] = [|m| m.max_file_lines = 9_999, |m| m.max_function_lines = 61];
        for f in bump {
            let mut cur = base.clone();
            f(&mut cur);
            let hint = evaluate_slop_ratchet(&cur, Some(&base)).remediation;
            assert!(!hint.unwrap_or_default().contains("slop-baseline"));
        }
    }

    #[test]
    fn test_legacy_and_equal_new_metrics_not_denied() {
        let legacy = serde_json::from_str::<SlopMetrics>(
            r#"{"claude_md_lines":30,"suppression_count":0,"max_file_lines":600,"crate_count":2}"#,
        );
        assert!(legacy.is_ok(), "legacy JSON must parse via serde(default)");
        let Ok(legacy) = legacy else {
            return;
        };
        assert_eq!(legacy.metrics_version, 0);
        let mut huge = legacy.clone();
        huge.max_function_lines = 5000;
        huge.max_nesting_depth = 200;
        huge.duplicate_blocks = 999;
        assert_eq!(
            evaluate_slop_ratchet(&huge, Some(&legacy)).decision,
            Decision::Allow
        );
        let base = v2_baseline();
        let equal = evaluate_slop_ratchet(&base, Some(&base));
        assert_eq!(equal.decision, Decision::Allow);
    }

    #[test]
    fn test_is_stale_tree_backwards_compat_and_diff() {
        // An empty (pre-tree_hash) or equal hash is never stale; a different one is.
        assert!(!is_stale_tree("", "blake3:current"));
        assert!(!is_stale_tree("blake3:same", "blake3:same"));
        assert!(is_stale_tree("blake3:old", "blake3:new"));
    }

    const VALID_VERDICT: &str = r#"{
        "schema_version":"validation_verdict/1","task_id":"T-1","gate":"G1",
        "validator_model":"m","verdict":"PASS","findings":[],
        "scope_ok":true,"slop_budget_ok":true,"evidence_refs":["e1"]
    }"#;

    #[test]
    fn test_validate_struct_valid_pass_allows() {
        let d = validate_struct_decision("validation_verdict.json", VALID_VERDICT);
        assert_eq!(d.decision, Decision::Allow);
        assert_eq!(d.exit_code, 0);
        assert_eq!(d.rule_id, "HG-STOP-STRUCT-OK");
    }

    #[test]
    fn test_validate_struct_unknown_field_denies() {
        let bad = VALID_VERDICT.replace("\"task_id\"", "\"task_id\",\"surprise\":true");
        let d = validate_struct_decision("validation_verdict.json", &bad);
        assert_eq!(d.decision, Decision::Deny);
        assert_eq!(d.exit_code, 2);
        assert_eq!(d.rule_id, "HG-STOP-INVALID-STRUCT");
    }

    #[test]
    fn test_detect_nvapi_secret_exposure() {
        // nvapi- with >=10 alphanum/underscore/hyphen chars after prefix is blocked
        assert!(detect_cli_secret_exposure(
            "curl -H \"Authorization: Bearer nvapi-AAAAAAAAAAAAAAAA\" x"
        )
        .is_some());
        assert!(detect_cli_secret_exposure("nvapi-ABCDEFGHIJ").is_some());
        assert!(detect_cli_secret_exposure("nvapi-abcdefghij-klmnop").is_some());
        // Less than 10 chars after prefix is allowed
        assert!(detect_cli_secret_exposure("nvapi-ABCDEFGH").is_none());
        // Environment variable reference is allowed
        assert!(detect_cli_secret_exposure("$NVIDIA_API_KEY").is_none());
        assert!(detect_cli_secret_exposure("export NVIDIA_API_KEY=nvapi-FAKE").is_none());
        // sk- and ghp_ still work
        assert!(detect_cli_secret_exposure("sk-ABCDEFGHIJKLMNO").is_some());
        assert!(detect_cli_secret_exposure("ghp_ABCDEFGHIJKLMNO").is_some());
    }
}
