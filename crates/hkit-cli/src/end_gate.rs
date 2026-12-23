//! End-of-run gate: run `hkit verify --diff` inline on auto hosts, then re-check.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use hkit_core::{
    compute_canonical_receipt_hash, failing_checks, Decision, EvidenceReceipt, HookDecision,
};
use serde_json::json;
use std::fs::{self, File};
use std::path::Path;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const END_GATE_BUDGET_SECS: u64 = 300;
const END_GATE_LOG_REL: &str = ".storage/receipts/end-gate.log";
const FAIL_LOG_REL: &str = ".storage/receipts/last-fail.log";
const LATEST_RECEIPT_REL: &str = ".storage/receipts/latest.json";

pub(crate) enum VerifyRun {
    Exited,
    TimedOut,
    SpawnFailed(String),
}

/// Spawn a verify child with a bounded wall-clock budget, killing it on timeout.
pub(crate) fn spawn_bounded(
    program: &Path,
    args: &[&str],
    dir: &Path,
    log: &Path,
    budget: Duration,
) -> VerifyRun {
    if let Some(parent) = log.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let Ok(out) = File::create(log) else {
        return VerifyRun::SpawnFailed(format!("cannot open log {}", log.display()));
    };
    let err = match out.try_clone() {
        Ok(file) => Stdio::from(file),
        Err(e) => return VerifyRun::SpawnFailed(e.to_string()),
    };
    let mut child = match Command::new(program)
        .args(args)
        .current_dir(dir)
        .env_remove("HKIT_AUTO_VERIFY")
        .stdin(Stdio::null())
        .stdout(Stdio::from(out))
        .stderr(err)
        .spawn()
    {
        Ok(child) => child,
        Err(e) => return VerifyRun::SpawnFailed(e.to_string()),
    };
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => return VerifyRun::Exited,
            Ok(None) if started.elapsed() >= budget => {
                let _ = child.kill();
                let _ = child.wait();
                return VerifyRun::TimedOut;
            }
            Ok(None) => thread::sleep(Duration::from_millis(200)),
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return VerifyRun::TimedOut;
            }
        }
    }
}

fn remediation(kind: &str, prefix: &str, auto: bool) -> String {
    // Explicit opt-out (`HKIT_AUTO_VERIFY=0`): the agent must run verification itself.
    if !auto {
        return if prefix == "HG-DONE" {
            "Run: hkit verify --diff, then resend the same command.".to_string()
        } else {
            "Run: hkit verify --diff, then finish again.".to_string()
        };
    }
    // Auto-verify already ran inline: never send the agent back to run it manually;
    // point at the actionable failure text carried in the reason instead.
    let tail = if prefix == "HG-DONE" {
        "resend the same command."
    } else {
        "finish again."
    };
    match kind {
        "fail" | "fail-remedy" => format!("Fix the failures above, then {tail}"),
        "timeout" => format!("Fix the slow or hanging check above, then {tail}"),
        "verify-error" => format!("Fix the verification error above, then {tail}"),
        _ => String::new(),
    }
}

fn tail_lines(path: &Path, limit: usize) -> Vec<String> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    raw.lines()
        .rev()
        .filter(|line| !line.trim().is_empty())
        .take(limit)
        .map(str::to_string)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect()
}

/// Append one JSON line per stop resolution to end-gate.log.
pub(crate) fn append_end_gate_log(repo: &Path, outcome: &str, auto_verify_s: u64, tree_hash: &str) {
    let path = repo.join(END_GATE_LOG_REL);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let mut payload = json!({
        "outcome": outcome,
        "auto_verify_s": auto_verify_s,
        "tree_hash": tree_hash,
    });
    if let Some(names) = read_failing_checks(repo, outcome) {
        if let Some(map) = payload.as_object_mut() {
            map.insert("failing_checks".to_string(), json!(names));
        }
    }
    let line = payload.to_string();
    use std::io::Write;
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(&path) {
        let _ = f.write_all(format!("{line}\n").as_bytes());
    }
}

/// Parse latest.json's failing_checks; empty when unreadable.
fn latest_failing_checks(repo: &Path) -> Vec<String> {
    let Ok(raw) = fs::read_to_string(repo.join(LATEST_RECEIPT_REL)) else {
        return Vec::new();
    };
    let Ok(r) = serde_json::from_str::<EvidenceReceipt>(&raw) else {
        return Vec::new();
    };
    r.failing_checks
}

/// Read failing_checks from the latest receipt, falling back to scanning
/// last-fail.log when the receipt has none (older binary).
fn read_failing_checks(repo: &Path, outcome: &str) -> Option<Vec<String>> {
    if !matches!(outcome, "HG-STOP-VERDICT-FAIL" | "HG-STOP-ZERO-TESTS") {
        return None;
    }
    let names = latest_failing_checks(repo);
    if !names.is_empty() {
        return Some(names);
    }
    let fail_log = repo.join(FAIL_LOG_REL);
    if let Ok(raw) = fs::read_to_string(&fail_log) {
        let names = failing_checks(&raw);
        if !names.is_empty() {
            return Some(names);
        }
    }
    None
}

/// Whether latest.json carries failing_checks names.
fn receipt_has_names(repo: &Path) -> bool {
    !latest_failing_checks(repo).is_empty()
}

/// Pushes failure-line suffix onto `reason` when there are no receipt names and
/// there are failure lines to report. Returns early otherwise.
fn push_failure_lines(repo: &Path, reason: &mut String) {
    let lines = failure_lines(repo);
    if lines.is_empty() {
        return;
    }
    reason.push(' ');
    reason.push_str(&lines.join("; "));
}

/// Returns the decision with older-receipt names appended when applicable.
/// Returns early when the receipt already has names or there are no names.
fn with_older_receipt_names(repo: &Path, decision: HookDecision) -> HookDecision {
    if receipt_has_names(repo) {
        return decision;
    }
    let Some(names) = read_failing_checks(repo, &decision.rule_id) else {
        return decision;
    };
    let reason = format!("{}. {}", decision.reason, names.join("; "));
    HookDecision {
        reason: capped(&reason, 2000),
        ..decision
    }
}

/// Re-evaluate the stop gate after an inline verify and surface its outcome.
pub(crate) fn resolve(
    repo: &Path,
    decision: HookDecision,
    prefix: &str,
    auto: bool,
    runner: &dyn Fn(&Path) -> VerifyRun,
) -> HookDecision {
    let is_receipt_mode = crate::loop_guard_state::shadow_state::auto_verify_mode(repo)
        == hkit_core::config::CompletionProofAutoVerify::Receipt;
    let tree_hash_now = crate::hook_state::compute_working_tree_hash(repo);
    if is_receipt_mode && crate::scoped_receipts::tampered(repo) {
        append_end_gate_log(repo, "HG-STOP-TAMPERED-RECEIPT", 0, &tree_hash_now);
        return HookDecision::deny(
            "HG-STOP-TAMPERED-RECEIPT",
            "a recorded check result failed its integrity check".to_string(),
            "Run the required checks again on the current files, then finish again.".to_string(),
        );
    }
    // HG-STOP-CODE-QUALITY cannot be fixed by re-verifying or receipts; pass through unchanged.
    if decision.rule_id == "HG-STOP-CODE-QUALITY" {
        append_end_gate_log(repo, &decision.rule_id, 0, &tree_hash_now);
        return decision;
    }
    if is_receipt_mode && crate::scoped_receipts::scoped_receipts_satisfied(repo) {
        append_end_gate_log(repo, "HG-STOP-SCOPED-RECEIPT", 0, &tree_hash_now);
        return HookDecision::allow(
            "HG-STOP-SCOPED-RECEIPT",
            "all required checks already passed on the current files".to_string(),
        );
    }
    // Transparent receipt reuse in the default (`always`) mode too: when every
    // configured verify command already ran successfully on the unchanged working
    // tree (recorded by the post hook), accept it instead of a duplicate verify run.
    // A recorded FAIL (HG-STOP-VERDICT-FAIL / HG-STOP-ZERO-TESTS) still re-verifies.
    if !is_receipt_mode
        && matches!(
            decision.rule_id.as_str(),
            "HG-STOP-NO-RECEIPT" | "HG-STOP-STALE-TREE" | "HG-STOP-EXPIRED-RECEIPT"
        )
        && crate::scoped_receipts::has_required_commands(repo)
        && crate::scoped_receipts::scoped_receipts_satisfied(repo)
    {
        append_end_gate_log(repo, "HG-STOP-SCOPED-RECEIPT", 0, &tree_hash_now);
        return HookDecision::allow(
            "HG-STOP-SCOPED-RECEIPT",
            "all required checks already passed on the current files".to_string(),
        );
    }
    let auto_verifiable = matches!(
        decision.rule_id.as_str(),
        "HG-STOP-NO-RECEIPT"
            | "HG-STOP-STALE-TREE"
            | "HG-STOP-EXPIRED-RECEIPT"
            | "HG-STOP-VERDICT-FAIL"
            | "HG-STOP-ZERO-TESTS"
    ) && {
        let stale_fail = matches!(
            decision.rule_id.as_str(),
            "HG-STOP-VERDICT-FAIL" | "HG-STOP-ZERO-TESTS"
        ) && latest_receipt_tree_differs(repo);
        !matches!(
            decision.rule_id.as_str(),
            "HG-STOP-VERDICT-FAIL" | "HG-STOP-ZERO-TESTS"
        ) || stale_fail
    };
    if !auto || !auto_verifiable {
        append_end_gate_log(repo, &decision.rule_id, 0, &tree_hash_now);
        let decision = with_older_receipt_names(repo, decision);
        return if auto_verifiable {
            HookDecision::deny(
                &decision.rule_id,
                decision.reason,
                remediation("fail", prefix, false),
            )
        } else {
            decision
        };
    };
    let started = Instant::now();
    let run = runner(repo);
    let elapsed_secs = started.elapsed().as_secs();
    match run {
        VerifyRun::TimedOut => {
            append_end_gate_log(repo, "HG-STOP-VERIFY-TIMEOUT", 0, &tree_hash_now);
            let mut reason = format!("verification did not finish within {END_GATE_BUDGET_SECS}s");
            let lines = failure_lines(repo);
            if !lines.is_empty() {
                reason.push_str(": ");
                reason.push_str(&lines.join("; "));
            }
            HookDecision::deny(
                "HG-STOP-VERIFY-TIMEOUT",
                capped(&reason, 800),
                remediation("timeout", prefix, true),
            )
        }
        VerifyRun::SpawnFailed(err) => {
            append_end_gate_log(repo, "HG-STOP-VERIFY-ERROR", 0, &tree_hash_now);
            HookDecision::deny(
                "HG-STOP-VERIFY-ERROR",
                capped(&format!("verification could not start: {err}"), 800),
                remediation("verify-error", prefix, true),
            )
        }
        VerifyRun::Exited => {
            let after = crate::hook_state::run_hook_stop(repo, 3600);
            if after.decision == Decision::Allow {
                append_end_gate_log(
                    repo,
                    "HG-STOP-AUTO-VERIFY-PASS",
                    elapsed_secs,
                    &tree_hash_now,
                );
                let reason = receipt_summary(repo)
                    .map(|summary| format!("all checks passed in {elapsed_secs}s ({summary})"))
                    .unwrap_or_else(|| format!("all checks passed in {elapsed_secs}s"));
                return HookDecision::allow("HG-STOP-AUTO-VERIFY-PASS", reason);
            }
            if matches!(
                after.rule_id.as_str(),
                "HG-STOP-VERDICT-FAIL" | "HG-STOP-ZERO-TESTS"
            ) {
                let mut reason = after.reason;
                if !reason.ends_with('.') {
                    reason.push('.');
                }
                if !receipt_has_names(repo) {
                    push_failure_lines(repo, &mut reason);
                }
                append_end_gate_log(repo, &after.rule_id, elapsed_secs, &tree_hash_now);
                return HookDecision::deny(
                    &after.rule_id,
                    capped(&reason, 2000),
                    remediation("fail-remedy", prefix, true),
                );
            }
            if matches!(
                after.rule_id.as_str(),
                "HG-STOP-NO-RECEIPT"
                    | "HG-STOP-STALE-TREE"
                    | "HG-STOP-EXPIRED-RECEIPT"
                    | "HG-STOP-VERIFY-ERROR"
                    | "HG-STOP-VERIFY-TIMEOUT"
            ) {
                let log = repo.join(END_GATE_LOG_REL);
                let lines = tail_lines(&log, 5).join("\n");
                return HookDecision::deny(
                    "HG-STOP-VERIFY-ERROR",
                    capped(&format!("verification produced no result: {lines}"), 800),
                    remediation("verify-error", prefix, true),
                );
            }
            after
        }
    }
}

fn capped(text: &str, max: usize) -> String {
    text.chars().take(max).collect()
}

fn receipt_summary(repo: &Path) -> Option<String> {
    let raw = fs::read_to_string(repo.join(LATEST_RECEIPT_REL)).ok()?;
    let r: EvidenceReceipt = serde_json::from_str(&raw).ok()?;
    Some(r.summary)
}

fn latest_receipt_tree_differs(repo: &Path) -> bool {
    let Ok(raw) = fs::read_to_string(repo.join(LATEST_RECEIPT_REL)) else {
        return false;
    };
    let Ok(r) = serde_json::from_str::<EvidenceReceipt>(&raw) else {
        return false;
    };
    if r.receipt_hash != compute_canonical_receipt_hash(&r) {
        return false;
    }
    r.working_tree_hash != crate::hook_state::compute_working_tree_hash(repo)
}

fn failure_lines(repo: &Path) -> Vec<String> {
    let path = repo.join(FAIL_LOG_REL);
    let lines = tail_lines(&path, 50);
    let picked: Vec<String> = lines
        .iter()
        .filter(|line| {
            line.starts_with("FAILED ")
                || line.starts_with("ERROR ")
                || line.starts_with("error[")
                || line.starts_with("error:")
                || line.contains("panicked")
        })
        .take(5)
        .cloned()
        .collect();
    if picked.is_empty() {
        tail_lines(&path, 5)
    } else {
        picked
    }
}

/// Inline auto-verify is ON by default; only an explicit `HKIT_AUTO_VERIFY=0`
/// opts out (kill switch for hosts that must never spawn a verify child).
pub(crate) fn auto_verify_enabled() -> bool {
    std::env::var("HKIT_AUTO_VERIFY").as_deref() != Ok("0")
}

/// Arguments for the inline verify child. `--ratchet` makes the stop gate enforce
/// the slop hard caps, not only the test and lint results (SPEC-H45 finding 8).
pub(crate) fn verify_diff_args(repo_arg: &str) -> [&str; 6] {
    [
        "--compact",
        "verify",
        "--diff",
        "--ratchet",
        "--repo",
        repo_arg,
    ]
}

/// Production runner: spawn the installed binary with `--compact verify --diff --ratchet`.
pub(crate) fn resolve_default(repo: &Path, decision: HookDecision, prefix: &str) -> HookDecision {
    let auto = auto_verify_enabled();
    let run = |target: &Path| -> VerifyRun {
        let program = match std::env::current_exe() {
            Ok(path) => path,
            Err(e) => return VerifyRun::SpawnFailed(e.to_string()),
        };
        let repo_arg = target.to_string_lossy().to_string();
        let log = target.join(END_GATE_LOG_REL);
        spawn_bounded(
            &program,
            &verify_diff_args(&repo_arg),
            target,
            &log,
            Duration::from_secs(END_GATE_BUDGET_SECS),
        )
    };
    resolve(repo, decision, prefix, auto, &run)
}

/// Receipt-bearing command gate, shared by `worker_done` and `git commit`.
pub(crate) fn receipt_gate(target: &Path, prefix: &str) -> Option<HookDecision> {
    let modes = crate::loop_guard_state::shadow_state::modes(target);
    let mut decision = crate::hook_state::run_hook_stop(target, 3600);
    if prefix == "HG-DONE" {
        let completion_mode =
            hkit_core::features::mode(&modes, hkit_core::features::Group::CompletionProof);
        if completion_mode != hkit_core::features::Mode::Deny {
            if decision.rule_id.starts_with("HG-STOP") {
                decision.rule_id = decision.rule_id.replacen("HG-STOP", prefix, 1);
            }
            return Some(decision);
        }
        let resolved = resolve_default(target, decision, prefix);
        let resolved = if resolved.rule_id.starts_with("HG-STOP") {
            let mut mapped = resolved;
            mapped.rule_id = mapped.rule_id.replacen("HG-STOP", "HG-DONE", 1);
            mapped
        } else {
            resolved
        };
        return Some(resolved);
    }
    if decision.decision == Decision::Deny {
        decision.rule_id = decision.rule_id.replacen("HG-STOP", prefix, 1);
        return Some(decision);
    }
    None
}

#[cfg(test)]
#[path = "end_gate_tests.rs"]
mod tests;
