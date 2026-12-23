use super::*;
use crate::hook_state::run_hook_stop;
use crate::verify::{LayerInputs, VerifyOptions};
use crate::{run_cmd_in, LayerArg};
use hkit_core::Decision;
use serde_json::Value;
use std::cell::Cell;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;

const PASS_SCRIPT: &str = "pass.sh";
const FAIL_SCRIPT: &str = "fail.sh";
const PASS_BODY: &str = "#!/bin/sh\necho 1 passed\n";
const FAIL_BODY: &str =
    "#!/bin/sh\necho 'FAILED tests/test_x.py::test_y - boom'\necho '1 failed'\nexit 1\n";

fn gate_repo(tag: &str, script: &str, body: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hkit-end-gate-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(dir.join("packs"));
    let _ = fs::create_dir_all(dir.join("src"));
    let _ = fs::write(
        dir.join("packs/python.json"),
        r##"{"language":"python","extensions":[".py"],"verify_commands":["echo unused"],"symbol_prefixes":["def "],"suppression_markers":["# noqa"]}"##,
    );
    let harness = format!(
        "version: 1\nproject_name: end-gate\nstacks: [python]\nverify_commands:\n  python:\n    - ./{script}\n"
    );
    let _ = fs::write(dir.join("harness.yaml"), harness);
    let _ = fs::write(dir.join("pyproject.toml"), "[project]\nname='end-gate'\n");
    let _ = fs::write(dir.join("src/test_x.py"), "def x():\n    return 1\n");
    let _ = fs::write(dir.join(".gitignore"), ".storage/\n");
    let _ = fs::write(dir.join(script), body);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Ok(meta) = fs::metadata(dir.join(script)) {
            let _ = fs::set_permissions(
                dir.join(script),
                fs::Permissions::from_mode(meta.permissions().mode() | 0o111),
            );
        }
    }
    for args in [vec!["init", "-q"], vec!["add", "-A"]] {
        let (ok, out) = run_cmd_in(&dir, "git", &args);
        assert!(ok, "git {args:?} failed: {out}");
    }
    let (ok, out) = run_cmd_in(
        &dir,
        "git",
        &[
            "-c",
            "user.email=t@e.st",
            "-c",
            "user.name=T",
            "commit",
            "-qm",
            "init",
            "--no-verify",
        ],
    );
    assert!(ok, "git commit failed: {out}");
    dir
}

fn dirty(dir: &Path) {
    let _ = fs::write(dir.join("src/test_x.py"), "def x():\n    return 2\n");
}

fn opts() -> VerifyOptions {
    VerifyOptions {
        diff: true,
        ratchet: false,
        update_ratchet: false,
        update_baseline: false,
        force: false,
        layer: LayerArg::All,
        layers: LayerInputs::default(),
    }
}

fn in_process(calls: &Cell<usize>) -> impl Fn(&Path) -> VerifyRun + '_ {
    move |target| {
        calls.set(calls.get() + 1);
        let _ = crate::verify::run_verify_with(opts(), target);
        VerifyRun::Exited
    }
}

fn scratch_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hkit-end-gate-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    dir
}

struct EnvRestore(Option<OsString>);

impl Drop for EnvRestore {
    fn drop(&mut self) {
        match &self.0 {
            Some(value) => std::env::set_var("HKIT_AUTO_VERIFY", value),
            None => std::env::remove_var("HKIT_AUTO_VERIFY"),
        }
    }
}

// SPEC-H26:AC-1
#[test]
fn auto_pass_runs_once_and_allows() {
    let dir = gate_repo("auto-pass", PASS_SCRIPT, PASS_BODY);
    dirty(&dir);
    let calls = Cell::new(0);
    let decision = resolve(
        &dir,
        run_hook_stop(&dir, 3600),
        "HG-STOP",
        true,
        &in_process(&calls),
    );
    assert_eq!(decision.decision, Decision::Allow);
    assert_eq!(decision.rule_id, "HG-STOP-AUTO-VERIFY-PASS");
    assert!(
        decision.reason.starts_with("all checks passed in"),
        "{}",
        decision.reason
    );
    assert_eq!(calls.get(), 1);
    assert!(dir.join(".storage/receipts/latest.json").exists());
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H26:AC-1
#[test]
fn auto_fail_denies_with_summary_and_fail_log() {
    let dir = gate_repo("auto-fail", FAIL_SCRIPT, FAIL_BODY);
    dirty(&dir);
    let calls = Cell::new(0);
    let decision = resolve(
        &dir,
        run_hook_stop(&dir, 3600),
        "HG-STOP",
        true,
        &in_process(&calls),
    );
    assert_eq!(decision.decision, Decision::Deny);
    assert_eq!(decision.rule_id, "HG-STOP-VERDICT-FAIL");
    assert!(decision.reason.contains("failed=1"), "{}", decision.reason);
    // SPEC-H28:AC-4
    assert!(
        decision
            .reason
            .contains("failed=1. FAILED tests/test_x.py::test_y"),
        "{}",
        decision.reason
    );
    assert!(
        decision.reason.contains("FAILED tests/test_x.py::test_y"),
        "{}",
        decision.reason
    );
    assert_eq!(
        decision.remediation.as_deref(),
        Some("Fix the failures above, then finish again.")
    );
    assert_eq!(calls.get(), 1);
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H28:AC-4
#[test]
fn fail_reason_has_no_trailing_space_without_failure_lines() {
    let dir = gate_repo("no-fail-lines", FAIL_SCRIPT, FAIL_BODY);
    let _ = crate::verify::run_verify_with(opts(), &dir);
    dirty(&dir);
    let _ = fs::write(dir.join(".storage/receipts/last-fail.log"), "");
    let calls = Cell::new(0);
    let noop = |_: &Path| {
        calls.set(calls.get() + 1);
        VerifyRun::Exited
    };
    let decision = resolve(&dir, run_hook_stop(&dir, 3600), "HG-STOP", true, &noop);
    assert_eq!(decision.rule_id, "HG-STOP-VERDICT-FAIL");
    assert!(decision.reason.ends_with('.'), "{}", decision.reason);
    assert!(!decision.reason.ends_with(' '), "{}", decision.reason);
    assert_eq!(calls.get(), 1);
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H26:AC-1
#[test]
fn fail_receipt_for_current_tree_skips_runner() {
    let dir = gate_repo("current-fail", FAIL_SCRIPT, FAIL_BODY);
    dirty(&dir);
    let _ = crate::verify::run_verify_with(opts(), &dir);
    let calls = Cell::new(0);
    let decision = resolve(
        &dir,
        run_hook_stop(&dir, 3600),
        "HG-STOP",
        true,
        &in_process(&calls),
    );
    assert_eq!(decision.rule_id, "HG-STOP-VERDICT-FAIL");
    assert_eq!(calls.get(), 0);
    let _ = fs::remove_dir_all(&dir);
}

// AH-I002-S01:AC-2 — a command that fails without output is named by its
// configured command text in the receipt.
#[test]
fn failed_command_is_named() {
    let dir = gate_repo("silent-fail", "silent.sh", "#!/bin/sh\nexit 1\n");
    dirty(&dir);
    let _ = crate::verify::run_verify_with(opts(), &dir);
    let raw = fs::read_to_string(dir.join(".storage/receipts/latest.json")).unwrap_or_default();
    let receipt: Value = serde_json::from_str(&raw).unwrap_or_default();
    let names: Vec<&str> = receipt["failing_checks"]
        .as_array()
        .map(|a| a.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    assert_eq!(receipt["verdict"], "FAIL", "{raw}");
    assert!(
        names.iter().any(|n| n.contains("'./silent.sh' failed")),
        "receipt must name the silent command: {names:?}"
    );
    let _ = fs::remove_dir_all(&dir);
}

// AH-I002-S01:AC-3 — cached FAIL names come from the receipt itself; last-fail.log is
// removed to prove the names are read from the receipt, not the log.
#[test]
fn cached_fail_names_the_test() {
    let dir = gate_repo("current-fail-cached", FAIL_SCRIPT, FAIL_BODY);
    dirty(&dir);
    let _ = crate::verify::run_verify_with(opts(), &dir);
    // Remove last-fail.log to prove names come from the receipt.
    let _ = fs::remove_file(dir.join(".storage/receipts/last-fail.log"));
    let calls = Cell::new(0);
    let decision = resolve(
        &dir,
        run_hook_stop(&dir, 3600),
        "HG-STOP",
        true,
        &in_process(&calls),
    );
    assert_eq!(decision.rule_id, "HG-STOP-VERDICT-FAIL");
    assert_eq!(calls.get(), 0, "runner must not be called for current tree");
    assert!(
        decision.reason.contains("tests/test_x.py::test_y"),
        "reason must name the failing test: {}",
        decision.reason
    );
    let log = fs::read_to_string(dir.join(".storage/receipts/end-gate.log")).unwrap_or_default();
    let last_line = log
        .lines()
        .rev()
        .find(|l| !l.trim().is_empty())
        .unwrap_or("");
    assert!(
        last_line.contains("tests/test_x.py::test_y"),
        "last end-gate.log line must name the failing test: {last_line}"
    );
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H28:AC-4 — cached FAIL from an older receipt (no failing_checks key) uses
// last-fail.log names; runner not called.
#[test]
fn cached_fail_from_older_receipt_uses_fail_log() {
    let dir = gate_repo("older-receipt-cached", FAIL_SCRIPT, FAIL_BODY);
    dirty(&dir);
    let _ = crate::verify::run_verify_with(opts(), &dir);
    // Strip the "failing_checks" key from latest.json to simulate an older receipt,
    // but keep last-fail.log so names can still be recovered from it.
    let receipt_path = dir.join(".storage/receipts/latest.json");
    let raw = fs::read_to_string(&receipt_path).unwrap_or_default();
    let mut value: Value = serde_json::from_str(&raw).unwrap_or_default();
    if let Some(obj) = value.as_object_mut() {
        obj.remove("failing_checks");
    }
    let _ = fs::write(
        &receipt_path,
        serde_json::to_string(&value).unwrap_or_default(),
    );
    let calls = Cell::new(0);
    let decision = resolve(
        &dir,
        run_hook_stop(&dir, 3600),
        "HG-STOP",
        true,
        &in_process(&calls),
    );
    assert_eq!(decision.rule_id, "HG-STOP-VERDICT-FAIL");
    assert_eq!(calls.get(), 0, "runner must not be called for current tree");
    assert!(
        decision.reason.contains("tests/test_x.py::test_y"),
        "reason must name the failing test: {}",
        decision.reason
    );
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H26:AC-1
#[test]
fn fail_receipt_for_older_tree_runs_runner() {
    let dir = gate_repo("older-fail", FAIL_SCRIPT, FAIL_BODY);
    let _ = crate::verify::run_verify_with(opts(), &dir);
    dirty(&dir);
    let calls = Cell::new(0);
    let decision = resolve(
        &dir,
        run_hook_stop(&dir, 3600),
        "HG-STOP",
        true,
        &in_process(&calls),
    );
    assert_eq!(decision.rule_id, "HG-STOP-VERDICT-FAIL");
    assert_eq!(calls.get(), 1);
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H26:AC-1
#[test]
fn tampered_receipt_is_unchanged() {
    let dir = gate_repo("tampered", PASS_SCRIPT, PASS_BODY);
    dirty(&dir);
    let _ = crate::verify::run_verify_with(opts(), &dir);
    let path = dir.join(".storage/receipts/latest.json");
    if let Ok(raw) = fs::read_to_string(&path) {
        if let Ok(mut value) = serde_json::from_str::<Value>(&raw) {
            value["summary"] = Value::from("tampered summary");
            let _ = fs::write(
                &path,
                serde_json::to_string_pretty(&value).unwrap_or_default(),
            );
        }
    }
    let before = run_hook_stop(&dir, 3600);
    assert_eq!(before.rule_id, "HG-STOP-TAMPERED-RECEIPT");
    let calls = Cell::new(0);
    let after = resolve(&dir, before.clone(), "HG-DONE", true, &in_process(&calls));
    assert_eq!(after, before);
    assert_eq!(calls.get(), 0);
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H26:AC-3
#[test]
fn auto_disabled_uses_exact_prefix_remediation() {
    let dir = gate_repo("no-auto", PASS_SCRIPT, PASS_BODY);
    dirty(&dir);
    let calls = Cell::new(0);
    let done = resolve(
        &dir,
        run_hook_stop(&dir, 3600),
        "HG-DONE",
        false,
        &in_process(&calls),
    );
    assert_eq!(done.rule_id, "HG-STOP-NO-RECEIPT");
    assert_eq!(
        done.remediation.as_deref(),
        Some("Run: hkit verify --diff, then resend the same command.")
    );
    let stop = resolve(
        &dir,
        run_hook_stop(&dir, 3600),
        "HG-STOP",
        false,
        &in_process(&calls),
    );
    assert_eq!(
        stop.remediation.as_deref(),
        Some("Run: hkit verify --diff, then finish again.")
    );
    assert_eq!(calls.get(), 0);
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H26:AC-2
#[test]
fn timeout_denies_with_prefix_remediation() {
    let dir = gate_repo("timeout", PASS_SCRIPT, PASS_BODY);
    dirty(&dir);
    let calls = Cell::new(0);
    let timed = |_: &Path| {
        calls.set(calls.get() + 1);
        VerifyRun::TimedOut
    };
    let stop = resolve(&dir, run_hook_stop(&dir, 3600), "HG-STOP", true, &timed);
    assert_eq!(stop.rule_id, "HG-STOP-VERIFY-TIMEOUT");
    assert_eq!(stop.reason, "verification did not finish within 300s");
    assert_eq!(
        stop.remediation.as_deref(),
        Some("Fix the slow or hanging check above, then finish again.")
    );
    assert!(
        !stop.reason.contains("hkit verify") && !stop.reason.contains(".storage"),
        "deny text must stay neutral: {}",
        stop.reason
    );
    let done = resolve(&dir, run_hook_stop(&dir, 3600), "HG-DONE", true, &timed);
    assert_eq!(
        done.remediation.as_deref(),
        Some("Fix the slow or hanging check above, then resend the same command.")
    );
    assert_eq!(calls.get(), 2);
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H26:AC-1
#[test]
fn exited_without_receipt_denies_with_log_tail() {
    let dir = gate_repo("no-receipt-log", PASS_SCRIPT, PASS_BODY);
    dirty(&dir);
    let _ = fs::create_dir_all(dir.join(".storage/receipts"));
    let _ = fs::write(
        dir.join(".storage/receipts/end-gate.log"),
        "noise\nFAIL [no-stack] x\n",
    );
    let calls = Cell::new(0);
    let noop = |_: &Path| {
        calls.set(calls.get() + 1);
        VerifyRun::Exited
    };
    let decision = resolve(&dir, run_hook_stop(&dir, 3600), "HG-DONE", true, &noop);
    assert_eq!(decision.rule_id, "HG-STOP-VERIFY-ERROR");
    assert!(decision.reason.contains("no-stack"), "{}", decision.reason);
    assert_eq!(
        decision.remediation.as_deref(),
        Some("Fix the verification error above, then resend the same command.")
    );
    assert_eq!(calls.get(), 1);
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H26:AC-2
#[test]
fn spawn_bounded_kills_child_after_budget() {
    let dir = scratch_dir("spawn-sleep");
    let log = dir.join(".storage/receipts/end-gate.log");
    let started = Instant::now();
    let run = spawn_bounded(
        Path::new("sleep"),
        &["5"],
        &dir,
        &log,
        std::time::Duration::from_secs(1),
    );
    assert!(matches!(run, VerifyRun::TimedOut));
    assert!(
        started.elapsed() < std::time::Duration::from_secs(3),
        "budget must be enforced"
    );
    assert!(log.exists(), "log file must be created");
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H26:AC-2
#[test]
fn spawn_bounded_reports_exited() {
    let dir = scratch_dir("spawn-true");
    let log = dir.join(".storage/receipts/end-gate.log");
    let run = spawn_bounded(
        Path::new("true"),
        &[],
        &dir,
        &log,
        std::time::Duration::from_secs(5),
    );
    assert!(matches!(run, VerifyRun::Exited));
    assert!(log.exists(), "log file must be created");
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H26:AC-4
#[test]
fn done_gate_remaps_and_commit_gate_is_unchanged() {
    let _guard = match crate::tests::ENV_LOCK.lock() {
        Ok(guard) => guard,
        Err(err) => err.into_inner(),
    };
    let _restore = EnvRestore(std::env::var_os("HKIT_AUTO_VERIFY"));
    // Explicit opt-out: `HKIT_AUTO_VERIFY=0` keeps the manual-verify remediation.
    std::env::set_var("HKIT_AUTO_VERIFY", "0");
    let dir = gate_repo("ac4", PASS_SCRIPT, PASS_BODY);
    dirty(&dir);
    let done = crate::hook_state::pre_receipt_gate(
        &dir,
        "orca orchestration send --type worker_done --outcome succeeded --body x",
    )
    .unwrap_or_else(|| HookDecision::allow("HG-DONE-MISSING", "pre gate returned None"));
    assert_eq!(done.rule_id, "HG-DONE-NO-RECEIPT");
    assert_eq!(
        done.remediation.as_deref(),
        Some("Run: hkit verify --diff, then resend the same command.")
    );
    let commit = crate::hook_state::pre_receipt_gate(&dir, "git commit -m wip")
        .unwrap_or_else(|| HookDecision::allow("HG-COMMIT-MISSING", "pre gate returned None"));
    assert_eq!(commit.rule_id, "HG-COMMIT-NO-RECEIPT");
    assert_eq!(
        commit.remediation.as_deref(),
        Some("Run `hkit verify --diff`.")
    );
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H39 T06b2: `completion_proof_auto_verify: receipt`
fn enable_receipt(dir: &Path) {
    let cfg = fs::read_to_string(dir.join("harness.yaml")).unwrap_or_default();
    let _ = fs::write(
        dir.join("harness.yaml"),
        format!("{cfg}completion_proof_auto_verify: receipt\n"),
    );
}

fn seed_scoped_receipt(dir: &Path, command: &str) {
    crate::scoped_receipts::record_pre_tree_hash(dir, command);
    crate::scoped_receipts::record_scoped_receipt(dir, command, true, true);
}

#[test]
fn receipt_mode_allows_without_spawning_when_receipts_cover_the_tree() {
    let dir = gate_repo("receipt-ok", PASS_SCRIPT, PASS_BODY);
    enable_receipt(&dir);
    dirty(&dir);
    seed_scoped_receipt(&dir, "./pass.sh");
    let calls = Cell::new(0);
    let decision = resolve(
        &dir,
        run_hook_stop(&dir, 3600),
        "HG-STOP",
        true,
        &in_process(&calls),
    );
    assert_eq!(decision.decision, Decision::Allow);
    assert_eq!(decision.rule_id, "HG-STOP-SCOPED-RECEIPT");
    assert_eq!(calls.get(), 0, "a covered tree must not auto-verify");
    let log = fs::read_to_string(dir.join(".storage/receipts/end-gate.log")).unwrap_or_default();
    assert!(
        log.contains("\"outcome\":\"HG-STOP-SCOPED-RECEIPT\"")
            && log.contains("\"auto_verify_s\":0"),
        "every stop resolution is logged: {log}"
    );
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn receipt_mode_spawns_when_the_tree_changed_after_the_receipt() {
    let dir = gate_repo("receipt-stale", PASS_SCRIPT, PASS_BODY);
    enable_receipt(&dir);
    dirty(&dir);
    seed_scoped_receipt(&dir, "./pass.sh");
    let _ = fs::write(dir.join("src/test_x.py"), "def x():\n    return 3\n");
    let calls = Cell::new(0);
    let noop = |_: &Path| {
        calls.set(calls.get() + 1);
        VerifyRun::Exited
    };
    let decision = resolve(&dir, run_hook_stop(&dir, 3600), "HG-STOP", true, &noop);
    assert_ne!(decision.rule_id, "HG-STOP-SCOPED-RECEIPT");
    assert_eq!(calls.get(), 1, "a stale receipt must auto-verify");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn receipt_mode_tampered_receipt_denies_without_spawning() {
    let dir = gate_repo("receipt-tamper", PASS_SCRIPT, PASS_BODY);
    enable_receipt(&dir);
    dirty(&dir);
    seed_scoped_receipt(&dir, "./pass.sh");
    let path = dir.join(".storage/harness/scoped_receipts.json");
    if let Ok(raw) = fs::read_to_string(&path) {
        let tampered = raw.replacen("\"./pass.sh\"", "\"true\"", 1);
        let _ = fs::write(&path, tampered);
    }
    let calls = Cell::new(0);
    let decision = resolve(
        &dir,
        run_hook_stop(&dir, 3600),
        "HG-STOP",
        true,
        &in_process(&calls),
    );
    assert_eq!(decision.decision, Decision::Deny);
    assert_eq!(decision.rule_id, "HG-STOP-TAMPERED-RECEIPT");
    assert_eq!(calls.get(), 0);
    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H53:AC-3 — HG-STOP-CODE-QUALITY passes through unchanged in receipt mode
#[test]
fn receipt_mode_passes_code_quality_deny_through_unchanged() {
    let dir = gate_repo("receipt-code-quality", PASS_SCRIPT, PASS_BODY);
    enable_receipt(&dir);
    dirty(&dir);
    seed_scoped_receipt(&dir, "./pass.sh");
    let calls = Cell::new(0);
    let decision = resolve(
        &dir,
        HookDecision::deny(
            "HG-STOP-CODE-QUALITY",
            "1 code-quality findings in changed files: app.py: HG-RATCHET-FUNCTION-LINES function exceeds 45 lines",
            "Fix these findings (split long functions, reduce nesting, fix ruff errors), then finish again.",
        ),
        "HG-STOP",
        true,
        &in_process(&calls),
    );
    assert_eq!(
        decision.decision,
        Decision::Deny,
        "code quality deny must not become allow"
    );
    assert_eq!(
        decision.rule_id, "HG-STOP-CODE-QUALITY",
        "rule_id must be unchanged"
    );
    assert_eq!(
        decision.reason,
        "1 code-quality findings in changed files: app.py: HG-RATCHET-FUNCTION-LINES function exceeds 45 lines",
        "reason must be unchanged"
    );
    assert_eq!(
        calls.get(),
        0,
        "must not spawn auto-verify for code quality"
    );
    let log = fs::read_to_string(dir.join(".storage/receipts/end-gate.log")).unwrap_or_default();
    assert!(
        log.contains("\"outcome\":\"HG-STOP-CODE-QUALITY\"") && log.contains("\"auto_verify_s\":0"),
        "code quality deny must be logged: {log}"
    );
    let _ = fs::remove_dir_all(&dir);
}

// Task 1: inline auto-verify defaults ON; only `HKIT_AUTO_VERIFY=0` opts out.
#[test]
fn auto_verify_defaults_on_unless_explicitly_disabled() {
    let _guard = match crate::tests::ENV_LOCK.lock() {
        Ok(guard) => guard,
        Err(err) => err.into_inner(),
    };
    let _restore = EnvRestore(std::env::var_os("HKIT_AUTO_VERIFY"));
    std::env::remove_var("HKIT_AUTO_VERIFY");
    assert!(auto_verify_enabled(), "unset must default to ON");
    std::env::set_var("HKIT_AUTO_VERIFY", "1");
    assert!(auto_verify_enabled());
    std::env::set_var("HKIT_AUTO_VERIFY", "0");
    assert!(!auto_verify_enabled(), "explicit 0 is the kill switch");
}

// Task 2: default (`always`) mode reuses a post-hook scoped receipt on the
// unchanged working tree instead of spawning a duplicate verify run.
#[test]
fn always_mode_reuses_scoped_receipt_without_spawning() {
    let dir = gate_repo("always-receipt-ok", PASS_SCRIPT, PASS_BODY);
    // No `completion_proof_auto_verify` key: the mode defaults to `always`.
    dirty(&dir);
    seed_scoped_receipt(&dir, "./pass.sh");
    let calls = Cell::new(0);
    let decision = resolve(
        &dir,
        run_hook_stop(&dir, 3600),
        "HG-STOP",
        true,
        &in_process(&calls),
    );
    assert_eq!(decision.decision, Decision::Allow);
    assert_eq!(decision.rule_id, "HG-STOP-SCOPED-RECEIPT");
    assert_eq!(calls.get(), 0, "a covered tree must not re-verify");
    let _ = fs::remove_dir_all(&dir);
}

// The inline verify must enforce the slop hard caps, not only tests and lint.
#[test]
fn inline_verify_passes_ratchet() {
    assert_eq!(
        verify_diff_args("/r"),
        ["--compact", "verify", "--diff", "--ratchet", "--repo", "/r"]
    );
}

// Task 2: any edit after the recorded run invalidates it (working_tree_hash binding).
#[test]
fn always_mode_edit_after_receipt_triggers_fresh_verify() {
    let dir = gate_repo("always-receipt-stale", PASS_SCRIPT, PASS_BODY);
    dirty(&dir);
    seed_scoped_receipt(&dir, "./pass.sh");
    let _ = fs::write(dir.join("src/test_x.py"), "def x():\n    return 3\n");
    let calls = Cell::new(0);
    let decision = resolve(
        &dir,
        run_hook_stop(&dir, 3600),
        "HG-STOP",
        true,
        &in_process(&calls),
    );
    assert_ne!(decision.rule_id, "HG-STOP-SCOPED-RECEIPT");
    assert_eq!(calls.get(), 1, "a changed tree must re-verify");
    let _ = fs::remove_dir_all(&dir);
}
