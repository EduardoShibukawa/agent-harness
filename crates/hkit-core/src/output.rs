//! Token-efficient CLI output formatting, failure signal extraction, and hints.

use crate::verify::{ceil_utf8_suffix, floor_utf8_prefix, format_verify_output};
use crate::{failing_checks, MAX_FAIL_OUTPUT_BYTES};
use serde_json::json;

/// Compact failure budget (2 KB) to avoid flooding LLM contexts on test/lint failures.
pub const COMPACT_FAIL_OUTPUT_BYTES: usize = 2048;

/// Major version of the Rust<->`hkit-dream` JSON/CLI contract. `hkit doctor`
/// compares this with `hkit-dream --contract-version` and warns on mismatch.
pub const DREAM_CONTRACT_MAJOR: u32 = 1;

/// Output verbosity mode shared across `hkit` CLI subcommands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum OutputMode {
    #[default]
    Normal,
    Compact,
    Json,
}

/// Extract high-signal failure lines from noisy test/linter output within `max_bytes`.
pub fn extract_failure_essential(raw: &str, max_bytes: usize) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return "verification failed without diagnostic output".to_string();
    }
    let lines: Vec<&str> = trimmed.lines().collect();
    let keep = select_failure_lines(&lines);
    let filtered = if keep.is_empty() {
        strip_runner_noise(&lines)
    } else {
        keep
    };
    let joined = if filtered.is_empty() {
        trimmed.to_string()
    } else {
        filtered.join("\n")
    };
    bound_utf8(&joined, max_bytes)
}

fn is_noise_line(line: &str) -> bool {
    let t = line.trim_start();
    if t.is_empty() {
        return true;
    }
    t.starts_with("Compiling ")
        || t.starts_with("Downloading ")
        || t.starts_with("Downloaded ")
        || t.starts_with("Checking ")
        || t.starts_with("Finished ")
        || t.starts_with("Running `")
        || t.starts_with("Running unittests")
        || t.starts_with("Doc-tests ")
        || (t.starts_with("test ") && t.ends_with(" ... ok"))
        || t.ends_with(" PASSED")
}

fn is_failure_marker(line: &str) -> bool {
    let t = line.trim_start();
    let lower = t.to_ascii_lowercase();
    t.starts_with("FAIL ")
        || t.starts_with("FAIL[")
        || t.starts_with("FAILED")
        || t.starts_with("error[")
        || t.starts_with("error:")
        || t.starts_with("E   ")
        || t.starts_with("failures:")
        || t.starts_with("Diff in ")
        || t.starts_with("--> ")
        || lower.contains("panicked at")
        || lower.contains("assertionerror")
        || lower.contains("assertion `")
        || (t.starts_with("test ") && t.ends_with("FAILED"))
        || (t.starts_with('[') && t.contains("(hint:"))
}

fn select_failure_lines<'a>(lines: &[&'a str]) -> Vec<&'a str> {
    let mut include = vec![false; lines.len()];
    let mut any = false;
    for (idx, line) in lines.iter().enumerate() {
        if is_failure_marker(line) {
            any = true;
            let start = idx.saturating_sub(1);
            let end = (idx + 3).min(lines.len());
            for flag in &mut include[start..end] {
                *flag = true;
            }
        }
    }
    if !any {
        return Vec::new();
    }
    lines
        .iter()
        .enumerate()
        .filter(|(idx, line)| include[*idx] && !is_noise_line(line))
        .map(|(_, line)| *line)
        .collect()
}

fn strip_runner_noise<'a>(lines: &[&'a str]) -> Vec<&'a str> {
    lines
        .iter()
        .copied()
        .filter(|line| !is_noise_line(line))
        .collect()
}

fn bound_utf8(text: &str, max_bytes: usize) -> String {
    if text.len() <= max_bytes {
        return text.to_string();
    }
    let marker = "\n...[truncated]...\n";
    if max_bytes <= marker.len() {
        return floor_utf8_prefix(text, max_bytes).to_string();
    }
    let budget = max_bytes - marker.len();
    let head = floor_utf8_prefix(text, budget / 2);
    let tail = ceil_utf8_suffix(text, budget.saturating_sub(budget / 2));
    format!("{head}{marker}{tail}")
}

/// Infer an actionable one-line hint for common verification/config failures.
pub fn infer_failure_hint(code: &str, text: &str) -> Option<&'static str> {
    let lower = text.to_ascii_lowercase();
    let code_upper = code.to_ascii_uppercase();
    if code_upper.contains("HG-CONFIG-INVALID") {
        return Some("fix harness.yaml syntax/schema and re-run `hkit doctor`");
    }
    if code_upper.contains("HG-PACK-INVALID") {
        return Some("fix invalid packs/*.json against pack schema");
    }
    if lower.contains("hg-secret-argv") {
        return Some("remove the secret from argv; pass via env or file");
    }
    if code_upper.contains("NO-STACK") {
        return Some("pass --repo pointing to a project with Cargo.toml/pyproject.toml/tsconfig.json or omit --diff");
    }
    if lower.contains("hg-ratchet") {
        return Some(
            "reduce code/slop metrics below baseline or run `--update-ratchet` if justified",
        );
    }
    if lower.contains("diff in ")
        || lower.contains("would reformat")
        || lower.contains("cargo fmt")
        || lower.contains("ruff format")
        || lower.contains("formatting")
    {
        return Some("run formatter (`cargo fmt` / `uv run ruff format .`) and re-verify");
    }
    if lower.contains("clippy") || lower.contains("ruff") || lower.contains("error[e") {
        return Some("fix the reported compiler/lint diagnostics above and re-run `hkit verify`");
    }
    if lower.contains("tests_run=0") || lower.contains("0 tests executed") {
        return Some("ensure at least 1 test executes in target scope");
    }
    None
}

/// Format `hkit verify` output respecting `OutputMode`.
pub fn format_verify_output_with_mode(
    mode: OutputMode,
    passed: bool,
    raw_output: &str,
    receipt_hash: &str,
    log_ref: Option<&str>,
) -> String {
    let hex_part = receipt_hash.strip_prefix("blake3:").unwrap_or(receipt_hash);
    let short_hash: String = hex_part.chars().take(12).collect();
    match mode {
        OutputMode::Normal => {
            let mut out = format_verify_output(passed, raw_output, receipt_hash);
            if !passed {
                append_failure_summary(&mut out, raw_output, log_ref);
            }
            out
        }
        OutputMode::Compact => {
            if passed {
                return format!("PASS [blake3:{short_hash}]");
            }
            let essential = extract_failure_essential(raw_output, COMPACT_FAIL_OUTPUT_BYTES);
            let mut out = format!("FAIL [blake3:{short_hash}]\n{essential}");
            let names = failing_checks(raw_output);
            push_failing_names(&mut out, &names);
            let hint = infer_failure_hint("verify", raw_output)
                .unwrap_or("fix failing checks above and re-run `hkit verify --diff`");
            let mut footer = format!("Hint: {hint}");
            if let Some(path) = log_ref {
                footer.push_str(&format!(" | Log: {path}"));
            }
            format!("{out}\n{footer}")
        }
        OutputMode::Json => {
            let payload = if passed {
                json!({
                    "verdict": "PASS",
                    "receipt_hash": format!("blake3:{short_hash}"),
                })
            } else {
                let essential = extract_failure_essential(raw_output, MAX_FAIL_OUTPUT_BYTES);
                json!({
                    "verdict": "FAIL",
                    "receipt_hash": format!("blake3:{short_hash}"),
                    "essential": essential,
                    "hint": infer_failure_hint("verify", raw_output),
                    "log": log_ref,
                })
            };
            serde_json::to_string(&payload).unwrap_or_else(|_| "{\"verdict\":\"FAIL\"}".to_string())
        }
    }
}

/// Append the actionable deny lines (`[HG-...] ... (hint: ...)`) and the persisted
/// log pointer after a FAIL body, so truncation never hides the reason.
fn append_failure_summary(out: &mut String, raw: &str, log_ref: Option<&str>) {
    let names: Vec<String> = failing_checks(raw);
    if names.is_empty() && log_ref.is_none() {
        return;
    }
    push_failing_names(out, &names);
    if let Some(path) = log_ref {
        out.push_str(&format!("\nfull log: {path}"));
    }
    out.push('\n');
}

fn push_failing_names(out: &mut String, names: &[String]) {
    out.push_str("\nfailing checks:");
    for name in names {
        out.push('\n');
        out.push_str(name);
    }
}

/// Format a concise single-token success (`ok`) or essential failure + hint.
pub fn format_compact_status(ok: bool, scope: &str, detail: &str, hint: Option<&str>) -> String {
    if ok {
        return "ok".to_string();
    }
    match hint {
        Some(h) if !h.is_empty() => format!("FAIL [{scope}] {detail}\nHint: {h}"),
        _ => format!("FAIL [{scope}] {detail}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn infer_failure_hint_secret_argv() {
        assert_eq!(
            infer_failure_hint("HG-SECRET-ARGV", "hg-secret-argv detected"),
            Some("remove the secret from argv; pass via env or file")
        );
    }

    #[test]
    fn extract_failure_essential_strips_compiler_and_passing_noise() {
        let noisy = "\
Compiling foo v0.1.0
Compiling bar v0.1.0
Finished `test` profile
test unit::fast ... ok
test unit::other ... ok
test unit::broken ... FAILED
failures:
---- unit::broken stdout ----
thread 'unit::broken' panicked at src/lib.rs:42:5:
assertion `left == right` failed
";
        let essential = extract_failure_essential(noisy, COMPACT_FAIL_OUTPUT_BYTES);
        assert!(!essential.contains("Compiling foo"));
        assert!(!essential.contains("unit::fast ... ok"));
        assert!(essential.contains("unit::broken ... FAILED"));
        assert!(essential.contains("panicked at src/lib.rs:42:5"));
    }

    #[test]
    fn format_verify_compact_returns_short_pass_and_hinted_fail() {
        let pass = format_verify_output_with_mode(
            OutputMode::Compact,
            true,
            "lots of logs",
            "blake3:abcdef1234567890",
            None,
        );
        assert_eq!(pass, "PASS [blake3:abcdef123456]");

        let fail = format_verify_output_with_mode(
            OutputMode::Compact,
            false,
            "Diff in src/main.rs:10\n",
            "blake3:abcdef1234567890",
            Some(".storage/receipts/last-fail.log"),
        );
        assert!(fail.starts_with("FAIL [blake3:abcdef123456]\n"));
        assert!(fail.contains("Diff in src/main.rs:10"));
        assert!(fail.contains("Hint: run formatter"));
        assert!(fail.contains("Log: .storage/receipts/last-fail.log"));
    }

    #[test]
    fn format_verify_json_is_single_line_and_valid() {
        let out = format_verify_output_with_mode(
            OutputMode::Json,
            false,
            "error[E0308]: mismatched types",
            "blake3:1122334455667788",
            None,
        );
        assert!(!out.contains('\n'));
        let parsed: serde_json::Value = serde_json::from_str(&out).unwrap_or_default();
        assert_eq!(parsed["verdict"], "FAIL");
        assert!(parsed["hint"].as_str().is_some());
    }

    #[test]
    fn format_compact_status_handles_ok_and_fail_with_hint() {
        assert_eq!(format_compact_status(true, "doctor", "", None), "ok");
        assert_eq!(
            format_compact_status(false, "doctor", "invalid harness.yaml", Some("run init")),
            "FAIL [doctor] invalid harness.yaml\nHint: run init"
        );
    }

    #[test]
    fn infer_failure_hint_ignores_information_substring_for_format() {
        assert_ne!(
            infer_failure_hint("verify", "See docs for more information\n"),
            Some("run formatter (`cargo fmt` / `uv run ruff format .`) and re-verify")
        );
        assert_eq!(
            infer_failure_hint("verify", "1 file would be reformatted; run ruff format\n"),
            Some("run formatter (`cargo fmt` / `uv run ruff format .`) and re-verify")
        );
    }
}

#[cfg(test)]
mod failure_summary_tests {
    use super::*;

    #[test]
    fn normal_fail_appends_hg_rule_lines_and_log_pointer() {
        let raw = "noise\n[HG-RATCHET-FILE-LINES] max_file_lines=763 exceeds budget 750 (hint: split the file)\nmore noise";
        let out = format_verify_output_with_mode(
            OutputMode::Normal,
            false,
            raw,
            "blake3:abcdef",
            Some(".storage/receipts/last-fail.log"),
        );
        assert!(out.contains("failing checks:"), "{out}");
        assert!(out.contains("[HG-RATCHET-FILE-LINES]"), "{out}");
        assert!(
            out.contains("full log: .storage/receipts/last-fail.log"),
            "{out}"
        );
        let pass =
            format_verify_output_with_mode(OutputMode::Normal, true, raw, "blake3:abcdef", None);
        assert_eq!(pass, "PASS [blake3:abcdef]");
    }
}
