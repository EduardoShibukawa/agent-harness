//! PreToolUse shell/guard policies, fail-closed Stop gate, and circuit breaker.

use crate::verify::detect_cli_secret_exposure;
use crate::{Decision, EvidenceReceipt, HookDecision, HookState, PreToolInput};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

use crate::shell_policy::{
    check_git_segment, check_orca_terminal_escape, check_protected_shell_mutation,
    check_worktree_removal, collect_protected_paths, is_sleep_polling_loop, path_hits_protected,
};
pub use crate::shell_policy::{
    find_command_head, is_git_commit_command, is_worker_done_success_command, split_shell_lists,
    split_shell_segments, tokenize_shell,
};

/// Append-only hook event for observability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HookEvent {
    pub timestamp_utc: String,
    pub phase: String,
    pub tool_name: Option<String>,
    pub target_path: Option<String>,
    pub decision: Decision,
    pub rule_id: String,
    pub reason: String,
    pub remediation: Option<String>,
    pub host: String,
    pub repo_root: String,
    pub payload_preview: Option<String>,
    pub trace_id: Option<String>,
    /// Metadata of an append-only PostToolUse hint (`id`, `kind`, `paths`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<serde_json::Value>,
    /// Rule whose deny was shadowed (present only on shadow events).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow_of: Option<Decision>,
    /// Basis label for shadow counterfactuals (e.g. "receipt_only").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow_basis: Option<String>,
    /// Short blake3 of the effective feature modes + env overrides (SPEC-H38).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub features_profile: Option<String>,
}

/// Append a hook event to the append-only JSONL log.
pub fn append_hook_event(repo_root: &Path, event: &HookEvent) {
    let events_dir = repo_root.join(".storage/harness");
    let _ = fs::create_dir_all(&events_dir);
    let events_path = events_dir.join("hook_events.jsonl");
    if let Ok(line) = serde_json::to_string(event) {
        let _ = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&events_path)
            .and_then(|mut f| std::io::Write::write_all(&mut f, format!("{line}\n").as_bytes()));
    }
}

fn format_names_part(names: &[String]) -> String {
    if names.is_empty() {
        return String::new();
    }
    let mut shown: Vec<&str> = Vec::new();
    let mut budget: usize = 1500;
    for name in names {
        let needed = name.len() + 2; // name + "; " separator
        if needed <= budget {
            shown.push(name);
            budget -= needed;
        } else {
            break;
        }
    }
    let omitted = names.len() - shown.len();
    if omitted == 0 {
        format!(". {}", shown.join("; "))
    } else {
        format!(
            ". {}; +{} more (see .storage/receipts/end-gate.log)",
            shown.join("; "),
            omitted
        )
    }
}

/// Evaluate PreToolUse policies for shell parser safety, Bronze RO protection,
/// CLI secret exposure, and blocked sleep polling loops.
pub fn evaluate_pre_tool_use(input: &PreToolInput) -> HookDecision {
    evaluate_pre_tool_use_modes(input, &crate::features::FeatureModes::default()).0
}

pub fn evaluate_pre_tool_use_modes(
    input: &PreToolInput,
    modes: &crate::features::FeatureModes,
) -> (HookDecision, Option<HookDecision>) {
    evaluate_pre_tool_use_with_override(input, modes, false)
}

/// `evaluate_pre_tool_use_modes` with the CLI boundary's owner-session flag for
/// `HG-ORCA-TERMINAL-ESCAPE`. The core reads no env itself, so it stays Sans-IO.
pub fn evaluate_pre_tool_use_with_override(
    input: &PreToolInput,
    modes: &crate::features::FeatureModes,
    owner_orca_override: bool,
) -> (HookDecision, Option<HookDecision>) {
    let protected = collect_protected_paths(&input.protected_paths);
    // A patch or multi-path tool carries every path it writes; checking only the first
    // one let an allow-path prefix hide a Bronze write.
    let mut targets: Vec<&str> = input.target_path.iter().map(String::as_str).collect();
    targets.extend(input.target_paths.iter().map(String::as_str));
    for target in targets {
        if !crate::loop_guard::is_read_only_tool(&input.tool_name)
            && path_hits_protected(target, &protected)
        {
            let own_artifact = input.target_paths.is_empty()
                && input.command.is_none()
                && ((crate::hook_payload::is_mutating_tool(&input.tool_name)
                    && !matches!(
                        input.tool_name.to_ascii_lowercase().as_str(),
                        "apply_patch" | "patch"
                    )
                    && crate::allowlist::is_agent_memory_path_in(target, &protected))
                    || (input.host == Some(crate::hook_payload::HostKind::Agy)
                        && crate::hook_payload::is_single_file_write_tool(&input.tool_name)
                        && crate::allowlist::is_agy_brain_artifact(target, &protected)));
            if !own_artifact {
                return (
                    HookDecision::deny(
                        "HG-BRONZE-READONLY",
                        format!(
                            "blocked mutating tool '{}' on protected Bronze path '{target}'",
                            input.tool_name
                        ),
                        "External Bronze sources are strictly READ-ONLY; use a detached worktree outside Bronze.",
                    ),
                    None,
                );
            }
        }
    }
    let Some(cmd) = input.command.as_deref() else {
        return (
            HookDecision::allow("HG-PRE-OK", "no shell command to inspect"),
            None,
        );
    };
    if let Some(reason) = detect_cli_secret_exposure(cmd) {
        return (
            HookDecision::deny(
                "HG-SECRET-ARGV",
                reason,
                "Pass secrets via stdin, file descriptor, or secret manager rather than CLI argv literals.",
            ),
            None,
        );
    }
    let (extracted, trigger) = crate::bronze_heredoc::extract_heredocs(cmd, &protected);
    if let Some(trigger) = trigger {
        let (reason, remediation) = match trigger {
            crate::bronze_script::Trigger::Marker(m) => (
                format!("blocked heredoc script body that builds a path with '{m}', which the gate cannot resolve statically"),
                "If this path is outside Bronze, write it as plain concatenation of a variable and a literal (e.g. d + '/a.csv' or Path(d) / 'a.csv'), or move the code to a script file. Bronze paths are read-only: do not rewrite a Bronze path to get past this check.",
            ),
            crate::bronze_script::Trigger::Literal => (
                "blocked heredoc script body that names a protected Bronze path".to_string(),
                "Bronze is read-only; keep scripts away from protected paths.",
            ),
        };
        return (
            HookDecision::deny("HG-BRONZE-READONLY", reason, remediation),
            None,
        );
    }
    let body = extracted.as_str();
    if let Some(decision) = crate::bronze_dynamic::check_dynamic_exec(body) {
        return (decision, None);
    }
    for list in split_shell_lists(body) {
        if let Some(decision) = crate::bronze_names::check_pipeline_writers(&list, &protected) {
            return (decision, None);
        }
    }
    let segments = split_shell_segments(body);
    let anti_mode = crate::features::mode(modes, crate::features::Group::AntiLoop);
    let mut shadowed: Option<HookDecision> = None;
    let sleep_deny = if anti_mode != crate::features::Mode::Off && is_sleep_polling_loop(&segments)
    {
        Some(HookDecision::deny(
            "HG-NO-SLEEP-POLL",
            "blocked sleep polling loop in shell command",
            "Blocked: while/until loops containing sleep, or any loop with sleep >= 2s. Allowed readiness pattern: one-shot pause outside loops, e.g. `server.py --port 8765 & sleep 1; curl -sf http://127.0.0.1:8765/health; kill $!`, or a bounded `for` retry with sleep < 2s; otherwise use event-driven waits or deterministic CLI checks",
        ))
    } else {
        None
    };
    if anti_mode == crate::features::Mode::Deny {
        if let Some(d) = sleep_deny {
            return (d, None);
        }
    }
    if anti_mode == crate::features::Mode::Shadow {
        if let Some(d) = sleep_deny {
            shadowed = Some(d);
        }
    }
    // Off: do not call is_sleep_polling_loop at all.
    for (seg_idx, seg) in segments.iter().enumerate() {
        let tokens = tokenize_shell(seg);
        let Some((cmd_idx, cmd_name)) = find_command_head(&tokens) else {
            if let Some(decision) = crate::bronze::check_headless_mention(seg, &tokens, &protected)
            {
                return (decision, None);
            }
            continue;
        };
        if cmd_name == "git" {
            if let Some(decision) = check_git_segment(&tokens[cmd_idx + 1..]) {
                return (decision, None);
            }
        }
        if let Some(decision) = check_worktree_removal(cmd_name, &tokens[cmd_idx + 1..]) {
            return (decision, None);
        }
        let orca_escape = check_orca_terminal_escape(cmd_name, &tokens[cmd_idx + 1..]);
        if let Some(decision) = orca_escape.filter(|_| !owner_orca_override) {
            return (decision, None);
        }
        let later_segment = seg_idx + 1 < segments.len();
        if let Some(decision) =
            crate::bronze::check_cd_ancestor(&tokens[cmd_idx..], later_segment, &protected)
        {
            return (decision, None);
        }
        if let Some(decision) =
            check_protected_shell_mutation(cmd_name, seg, &tokens[cmd_idx..], &protected)
        {
            return (decision, None);
        }
    }
    // Last resort for grouping/substitution the per-segment checks above cannot nest; running
    // it after them keeps their specific denials and hints.
    if let Some(decision) = crate::bronze_names::check_compound_writers(body, &protected) {
        return (decision, None);
    }
    (
        HookDecision::allow("HG-PRE-OK", "command satisfies PreToolUse invariants"),
        shadowed,
    )
}

/// Canonical blake3 hash over the security-relevant EvidenceReceipt fields.
pub fn compute_canonical_receipt_hash(r: &EvidenceReceipt) -> String {
    let mut canonical = format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        r.receipt_id,
        r.git_sha,
        r.working_tree_hash,
        r.verdict,
        r.tests_run,
        r.tests_passed,
        r.tests_failed,
        r.ratchet_status,
        r.epoch_secs,
        r.summary
    );
    if let Some(p) = &r.features_profile {
        canonical.push_str(&format!("|{p}"));
    }
    format!("blake3:{}", blake3::hash(canonical.as_bytes()).to_hex())
}

/// Fail-closed Stop gate enforcing a valid, non-zero-test, tree-hash-matched,
/// unexpired, hash-tamper-free receipt.
pub fn evaluate_stop_gate(
    receipt: Option<&EvidenceReceipt>,
    current_tree_hash: &str,
    max_age_secs: u64,
    now_epoch_secs: u64,
) -> HookDecision {
    let Some(r) = receipt else {
        return HookDecision::deny(
            "HG-STOP-NO-RECEIPT",
            "no passing verification recorded for the current changes".to_string(),
            "Run `hkit verify --diff`.".to_string(),
        );
    };
    // Tamper check first — always takes precedence.
    if r.receipt_hash != compute_canonical_receipt_hash(r) {
        return HookDecision::deny(
            "HG-STOP-TAMPERED-RECEIPT",
            "verification did not pass for the current changes".to_string(),
            "Verify the current changes again.".to_string(),
        );
    }
    // SPEC-H52:AC-2 — no-tests marker on a FAIL receipt gets a specific stop code
    // and remediation, distinct from generic verdict-fail.
    if r.verdict != "PASS" && r.summary.contains("HG-VERIFY-NO-TESTS") {
        let summary: String = r.summary.chars().take(300).collect();
        let names_part = format_names_part(&r.failing_checks);
        return HookDecision::deny(
            "HG-STOP-ZERO-TESTS",
            format!("verification failed: {summary}{names_part}"),
            "The test runner collected no tests; nothing is failing. Add a test file that exercises your change (for example tests/test_<module>.py), then finish again.".to_string(),
        );
    }
    let checks = [
        (r.verdict != "PASS", "HG-STOP-VERDICT-FAIL"),
        (
            r.tests_run == 0 || r.tests_failed > 0 || r.tests_passed == 0,
            "HG-STOP-ZERO-TESTS",
        ),
        (
            r.working_tree_hash != current_tree_hash,
            "HG-STOP-STALE-TREE",
        ),
        (
            now_epoch_secs.saturating_sub(r.epoch_secs) > max_age_secs,
            "HG-STOP-EXPIRED-RECEIPT",
        ),
    ];
    for (bad, id) in checks {
        if bad {
            let reason = if !r.summary.trim().is_empty()
                && matches!(id, "HG-STOP-VERDICT-FAIL" | "HG-STOP-ZERO-TESTS")
            {
                let summary: String = r.summary.chars().take(300).collect();
                let names_part = format_names_part(&r.failing_checks);
                format!("verification failed: {summary}{names_part}")
            } else {
                "verification did not pass for the current changes".to_string()
            };
            let remediation = match id {
                "HG-STOP-VERDICT-FAIL" | "HG-STOP-ZERO-TESTS" => {
                    "Fix the failing checks listed above, then finish again."
                }
                "HG-STOP-STALE-TREE" => {
                    "The files changed since the last verification; verify the current changes again."
                }
                _ => "Verify the current changes again.",
            };
            return HookDecision::deny(id, reason, remediation.to_string());
        }
    }
    HookDecision::allow("HG-STOP-OK", "fresh content-bound PASS receipt verified")
}

/// Track consecutive identical failures and trip a 3x circuit breaker (`exit 2`),
/// resetting immediately on any clean execution (`None`).
pub fn update_circuit_breaker(
    state: &mut HookState,
    failure_signature: Option<&str>,
) -> HookDecision {
    let Some(sig) = failure_signature.map(str::trim).filter(|s| !s.is_empty()) else {
        state.consecutive_failures = 0;
        state.last_failure_signature = None;
        state.thrash_count = 0;
        return HookDecision::allow("HG-POST-RESET", "clean execution reset circuit breaker");
    };
    let norm = normalize_failure_signature(sig);
    if state.last_failure_signature.as_deref() == Some(norm.as_str()) {
        state.consecutive_failures = state.consecutive_failures.saturating_add(1);
    } else {
        state.consecutive_failures = 1;
        state.last_failure_signature = Some(norm);
    }
    if state.consecutive_failures >= 2 {
        state.thrash_count = state.thrash_count.saturating_add(1);
    }
    if state.consecutive_failures >= 3 {
        state.total_denies = state.total_denies.saturating_add(1);
        state.recent_denies = state.recent_denies.saturating_add(1);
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
        format!(
            "recorded failure {}/3 before circuit breaker",
            state.consecutive_failures
        ),
    )
}

/// Decide whether an Antigravity `Stop` hook may force the agent to continue.
pub fn should_agy_stop_continue(
    termination_reason: &str,
    continuation_active: bool,
    tree_dirty: bool,
) -> bool {
    termination_reason == "NO_TOOL_CALL" && !continuation_active && tree_dirty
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

#[cfg(test)]
#[rustfmt::skip]
#[path = "hooks_tests.rs"]
mod hook_tests;
