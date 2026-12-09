//! Stop-quality wiring tests (SPEC-H53:AC-3) — mode and cap through evaluate_stop_with_cap.
use crate::hook_state::evaluate_stop_with_cap;
use hkit_core::{
    features::{self, FeatureModes, Group, Mode},
    normalize_hook_payload, Decision,
};
use serde_json::json;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Hold ENV_LOCK and force `HKIT_AUTO_VERIFY=0` for deterministic cap tests.
struct EnvOff {
    _guard: std::sync::MutexGuard<'static, ()>,
    saved_auto: Option<std::ffi::OsString>,
    saved_require: Option<std::ffi::OsString>,
}

impl EnvOff {
    fn new(auto: &str, require_edit: Option<&str>) -> EnvOff {
        let guard = crate::tests::ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let saved_auto = std::env::var_os("HKIT_AUTO_VERIFY");
        let saved_require = std::env::var_os("HKIT_REQUIRE_EDIT");
        std::env::set_var("HKIT_AUTO_VERIFY", auto);
        match require_edit {
            Some(v) => std::env::set_var("HKIT_REQUIRE_EDIT", v),
            None => std::env::remove_var("HKIT_REQUIRE_EDIT"),
        }
        EnvOff {
            _guard: guard,
            saved_auto,
            saved_require,
        }
    }
}

impl Drop for EnvOff {
    fn drop(&mut self) {
        match &self.saved_auto {
            Some(v) => std::env::set_var("HKIT_AUTO_VERIFY", v),
            None => std::env::remove_var("HKIT_AUTO_VERIFY"),
        }
        match &self.saved_require {
            Some(v) => std::env::set_var("HKIT_REQUIRE_EDIT", v),
            None => std::env::remove_var("HKIT_REQUIRE_EDIT"),
        }
    }
}

fn temp_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("hkit-sq-cap-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    let _ = fs::create_dir_all(&dir);
    dir
}

fn init_git_repo(repo: &Path) {
    Command::new("git")
        .args(["init"])
        .current_dir(repo)
        .output()
        .unwrap();
    Command::new("git")
        .args(["config", "user.email", "test@test.com"])
        .current_dir(repo)
        .output()
        .unwrap();
    Command::new("git")
        .args(["config", "user.name", "Test"])
        .current_dir(repo)
        .output()
        .unwrap();
}

fn write_harness_yaml(repo: &Path, features_yaml: &str) {
    let yaml = format!(
        "version: 1\nproject_name: test\n{features_yaml}\n",
        features_yaml = features_yaml
    );
    fs::write(repo.join("harness.yaml"), yaml).unwrap();
}

fn git_repo_flat(tag: &str) -> PathBuf {
    let dir = temp_dir(tag);
    init_git_repo(&dir);
    // Write .gitignore to ignore .storage/
    fs::write(dir.join(".gitignore"), ".storage/\n").unwrap();
    // Write a minimal harness.yaml with flat root (no src/)
    write_harness_yaml(
        &dir,
        "features:\n  code_quality: deny\n  completion_proof: off\n",
    );
    // Commit a clean 2-line app.py
    fs::write(dir.join("app.py"), "def f():\n    return 1\n").unwrap();
    Command::new("git")
        .args(["add", "app.py"])
        .current_dir(&dir)
        .output()
        .unwrap();
    Command::new("git")
        .args(["commit", "-q", "-m", "init", "--no-verify"])
        .current_dir(&dir)
        .output()
        .unwrap();
    // Write the 50-line giant() as the uncommitted edit
    let mut body = String::from("def giant():\n");
    for i in 0..49 {
        body.push_str(&format!("    x = {i}\n"));
    }
    body.push_str("    return x\n");
    fs::write(dir.join("app.py"), &body).unwrap();
    dir
}

fn modes_with(cq: Mode, cp: Mode) -> FeatureModes {
    FeatureModes {
        code_quality: cq,
        completion_proof: cp,
        ..Default::default()
    }
}

// SPEC-H57:AC-1 — after_verify unit tests
#[test]
fn spec_h57_ac1_after_verify_unit() {
    use crate::stop_quality::after_verify;
    use hkit_core::{Decision, HookDecision};

    let dir = git_repo_flat("h57-ac1");
    let _env = EnvOff::new("0", None);

    let modes_deny_deny = modes_with(Mode::Deny, Mode::Deny);
    let modes_off_deny = modes_with(Mode::Off, Mode::Deny);

    // Case 1: raw deny HG-STOP-NO-RECEIPT, resolved allow HG-STOP-AUTO-VERIFY-PASS -> deny HG-STOP-CODE-QUALITY naming app.py
    let raw = HookDecision::deny(
        "HG-STOP-NO-RECEIPT",
        "no receipt".to_string(),
        "run verify".to_string(),
    );
    let resolved = HookDecision::allow("HG-STOP-AUTO-VERIFY-PASS", "all checks passed".to_string());
    let result = after_verify(&dir, &modes_deny_deny, &raw, resolved.clone());
    assert_eq!(result.decision, Decision::Deny);
    assert_eq!(result.rule_id, "HG-STOP-CODE-QUALITY");
    assert!(
        result.reason.contains("app.py"),
        "reason should name app.py: {}",
        result.reason
    );

    // Case 2: same raw, resolved deny HG-STOP-VERIFY-ERROR -> unchanged deny
    let raw2 = HookDecision::deny(
        "HG-STOP-NO-RECEIPT",
        "no receipt".to_string(),
        "run verify".to_string(),
    );
    let resolved2 = HookDecision::deny(
        "HG-STOP-VERIFY-ERROR",
        "verify failed".to_string(),
        "fix and retry".to_string(),
    );
    let result2 = after_verify(&dir, &modes_deny_deny, &raw2, resolved2);
    assert_eq!(result2.decision, Decision::Deny);
    assert_eq!(result2.rule_id, "HG-STOP-VERIFY-ERROR");

    // Case 3: raw allow HG-STOP-OK, resolved allow HG-STOP-OK -> unchanged (no second check)
    let raw3 = HookDecision::allow("HG-STOP-OK", "clean".to_string());
    let resolved3 = HookDecision::allow("HG-STOP-OK", "clean".to_string());
    let result3 = after_verify(&dir, &modes_deny_deny, &raw3, resolved3);
    assert_eq!(result3.decision, Decision::Allow);
    assert_eq!(result3.rule_id, "HG-STOP-OK");

    // Case 4: raw deny HG-STOP-CODE-QUALITY, resolved same -> unchanged
    let raw4 = HookDecision::deny(
        "HG-STOP-CODE-QUALITY",
        "5 code-quality findings in changed files:\napp.py: HG-RATCHET-NESTING nesting depth 7"
            .to_string(),
        "fix it".to_string(),
    );
    let resolved4 = raw4.clone();
    let result4 = after_verify(&dir, &modes_deny_deny, &raw4, resolved4);
    assert_eq!(result4.decision, Decision::Deny);
    assert_eq!(result4.rule_id, "HG-STOP-CODE-QUALITY");

    // Case 5: modes code_quality: Off with first pair -> unchanged Allow
    let result5 = after_verify(&dir, &modes_off_deny, &raw, resolved.clone());
    assert_eq!(result5.decision, Decision::Allow);
    assert_eq!(result5.rule_id, "HG-STOP-AUTO-VERIFY-PASS");

    let _ = fs::remove_dir_all(&dir);
}

// SPEC-H53:AC-3
#[test]
fn spec_h53_ac3_shadow_mode_returns_shadowed_deny() {
    let dir = git_repo_flat("ac3-shadow");
    let _env = EnvOff::new("0", None);

    let payload = json!({"session_id": "s-shadow", "require_dirty": true});
    let modes = modes_with(Mode::Shadow, Mode::Off);

    let (applied, shadowed) =
        evaluate_stop_with_cap(&dir, Some(&normalize_hook_payload(&payload)), 3600, &modes);

    // Applied should be allow (shadow mode lets it through)
    assert_eq!(
        applied.decision,
        Decision::Allow,
        "shadow mode should allow the stop"
    );
    assert_eq!(applied.rule_id, "HG-STOP-OK");

    // Shadowed should contain the code-quality deny
    assert!(shadowed.is_some(), "shadowed deny should be present");
    let shadowed = shadowed.unwrap();
    assert_eq!(shadowed.decision, Decision::Deny);
    assert_eq!(
        shadowed.rule_id, "HG-STOP-CODE-QUALITY",
        "shadowed rule_id should be HG-STOP-CODE-QUALITY: {}",
        shadowed.rule_id
    );
    assert!(
        shadowed.reason.contains("app.py"),
        "shadowed reason should name app.py: {}",
        shadowed.reason
    );

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn spec_h53_ac3_deny_mode_returns_deny() {
    let dir = git_repo_flat("ac3-deny");
    let _env = EnvOff::new("0", None);

    let payload = json!({"session_id": "s-deny", "require_dirty": true});
    let modes = modes_with(Mode::Deny, Mode::Off);

    let (applied, shadowed) =
        evaluate_stop_with_cap(&dir, Some(&normalize_hook_payload(&payload)), 3600, &modes);

    // Applied should be deny with HG-STOP-CODE-QUALITY
    assert_eq!(
        applied.decision,
        Decision::Deny,
        "deny mode should deny the stop"
    );
    assert_eq!(
        applied.rule_id, "HG-STOP-CODE-QUALITY",
        "applied rule_id should be HG-STOP-CODE-QUALITY: {}",
        applied.rule_id
    );
    assert!(
        applied.reason.contains("app.py"),
        "applied reason should name app.py: {}",
        applied.reason
    );

    // No shadowed decision in deny mode
    assert!(shadowed.is_none(), "shadowed should be None in deny mode");

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn spec_h53_ac3_cap_allows_third_stop_same_tree() {
    let dir = git_repo_flat("ac3-cap");
    let _env = EnvOff::new("0", None);

    let payload = json!({"session_id": "s-cap", "require_dirty": true});
    let modes = modes_with(Mode::Deny, Mode::Off);

    // First stop - deny
    let (d1, _) =
        evaluate_stop_with_cap(&dir, Some(&normalize_hook_payload(&payload)), 3600, &modes);
    assert_eq!(d1.rule_id, "HG-STOP-CODE-QUALITY");
    assert_eq!(d1.decision, Decision::Deny);

    // Second stop - deny
    let (d2, _) =
        evaluate_stop_with_cap(&dir, Some(&normalize_hook_payload(&payload)), 3600, &modes);
    assert_eq!(d2.rule_id, "HG-STOP-CODE-QUALITY");
    assert_eq!(d2.decision, Decision::Deny);

    // Third stop - allowed by cap (HG-STOP-UNSATISFIED)
    let (d3, _) =
        evaluate_stop_with_cap(&dir, Some(&normalize_hook_payload(&payload)), 3600, &modes);
    assert_eq!(d3.decision, Decision::Allow);
    assert_eq!(d3.rule_id, "HG-STOP-UNSATISFIED");
    assert!(d3.reason.contains("stop gate retry cap exhausted"));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn spec_h53_ac3_group_for_rule_code_quality() {
    let group = features::group_for_rule("HG-STOP-CODE-QUALITY");
    assert_eq!(group, Group::CodeQuality);
}

// SPEC-H57:AC-2 — wired in the stop (evaluate_stop_with_cap with scoped receipt)
#[test]
fn spec_h57_ac2_wired_in_stop() {
    use crate::hook_state::run_hook_stop;
    use crate::scoped_receipts::{record_pre_tree_hash, record_scoped_receipt};
    use hkit_core::Decision;

    // Helper to create a flat git repo with harness.yaml that has verify_commands and python stack
    fn git_repo_h57(tag: &str) -> PathBuf {
        let dir = temp_dir(tag);
        init_git_repo(&dir);
        fs::write(dir.join(".gitignore"), ".storage/\n").unwrap();
        // harness.yaml with stacks: [python], verify_commands, and features
        let yaml = r#"version: 1
project_name: test
stacks:
  - python
verify_commands:
  python:
    - ./pass.sh
features:
  code_quality: deny
  completion_proof: deny
"#;
        fs::write(dir.join("harness.yaml"), yaml).unwrap();
        // Executable pass.sh that prints "1 passed"
        fs::write(dir.join("pass.sh"), "#!/bin/sh\necho 1 passed\n").unwrap();
        Command::new("chmod")
            .args(["+x", "pass.sh"])
            .current_dir(&dir)
            .output()
            .unwrap();
        // Commit a clean 2-line app.py
        fs::write(dir.join("app.py"), "def f():\n    return 1\n").unwrap();
        Command::new("git")
            .args(["add", "app.py", "pass.sh", "harness.yaml"])
            .current_dir(&dir)
            .output()
            .unwrap();
        Command::new("git")
            .args(["commit", "-q", "-m", "init", "--no-verify"])
            .current_dir(&dir)
            .output()
            .unwrap();
        // Write the 50-line giant() as the uncommitted edit
        let mut body = String::from("def giant():\n");
        for i in 0..49 {
            body.push_str(&format!("    x = {i}\n"));
        }
        body.push_str("    return x\n");
        fs::write(dir.join("app.py"), &body).unwrap();
        dir
    }

    let dir = git_repo_h57("h57-ac2");
    let _env = EnvOff::new("0", None);

    // Precondition: run_hook_stop returns HG-STOP-NO-RECEIPT (proves the gap path)
    let raw_stop = run_hook_stop(&dir, 3600);
    assert_eq!(raw_stop.rule_id, "HG-STOP-NO-RECEIPT");

    // Seed scoped receipt for "./pass.sh" on the current tree
    record_pre_tree_hash(&dir, "./pass.sh");
    record_scoped_receipt(&dir, "./pass.sh", true, true);

    let payload = json!({"session_id": "s-h57", "require_dirty": true});
    let modes = modes_with(Mode::Deny, Mode::Deny);

    // Stop 1: deny HG-STOP-CODE-QUALITY
    let (d1, s1) =
        evaluate_stop_with_cap(&dir, Some(&normalize_hook_payload(&payload)), 3600, &modes);
    assert_eq!(d1.decision, Decision::Deny);
    assert_eq!(d1.rule_id, "HG-STOP-CODE-QUALITY");
    assert!(s1.is_none());

    // Stop 2: deny HG-STOP-CODE-QUALITY
    let (d2, s2) =
        evaluate_stop_with_cap(&dir, Some(&normalize_hook_payload(&payload)), 3600, &modes);
    assert_eq!(d2.decision, Decision::Deny);
    assert_eq!(d2.rule_id, "HG-STOP-CODE-QUALITY");
    assert!(s2.is_none());

    // Stop 3: allowed by cap (HG-STOP-UNSATISFIED)
    let (d3, s3) =
        evaluate_stop_with_cap(&dir, Some(&normalize_hook_payload(&payload)), 3600, &modes);
    assert_eq!(d3.decision, Decision::Allow);
    assert_eq!(d3.rule_id, "HG-STOP-UNSATISFIED");
    assert!(d3.reason.contains("stop gate retry cap exhausted"));
    assert!(s3.is_none());

    // Shadow test: fresh session that first got one deny (so its stop_gate.json exists)
    let payload_shadow = json!({"session_id": "s-h57-shadow", "require_dirty": true});
    let modes_shadow_first = modes_with(Mode::Deny, Mode::Deny);
    // First stop in shadow session: deny HG-STOP-CODE-QUALITY, creates stop_gate.json
    let (d_shadow1, _) = evaluate_stop_with_cap(
        &dir,
        Some(&normalize_hook_payload(&payload_shadow)),
        3600,
        &modes_shadow_first,
    );
    assert_eq!(d_shadow1.decision, Decision::Deny);
    assert_eq!(d_shadow1.rule_id, "HG-STOP-CODE-QUALITY");

    // Now same session with code_quality: Shadow -> applied Allow HG-STOP-OK, shadowed Some HG-STOP-CODE-QUALITY
    let modes_shadow_second = modes_with(Mode::Shadow, Mode::Deny);
    let (d_shadow2, s_shadow2) = evaluate_stop_with_cap(
        &dir,
        Some(&normalize_hook_payload(&payload_shadow)),
        3600,
        &modes_shadow_second,
    );
    assert_eq!(d_shadow2.decision, Decision::Allow);
    assert_eq!(d_shadow2.rule_id, "HG-STOP-OK");
    assert!(s_shadow2.is_some());
    let shadowed = s_shadow2.unwrap();
    assert_eq!(shadowed.decision, Decision::Deny);
    assert_eq!(shadowed.rule_id, "HG-STOP-CODE-QUALITY");

    // The stop_gate.json for s-h57-shadow should be removed (clean tree allow path)
    let stop_gate_path =
        crate::state_store::session_dir(&dir, "s-h57-shadow").join("stop_gate.json");
    assert!(
        !stop_gate_path.exists(),
        "stop_gate.json should be removed after Allow"
    );

    let _ = fs::remove_dir_all(&dir);
}
