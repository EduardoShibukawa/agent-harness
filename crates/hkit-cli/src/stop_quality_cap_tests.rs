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
    // Write a 50-line function in root app.py (flat root, no src/)
    let mut body = String::from("def giant():\n");
    for i in 0..49 {
        body.push_str(&format!("    x = {i}\n"));
    }
    body.push_str("    return x\n");
    fs::write(dir.join("app.py"), &body).unwrap();
    // Stage it so it shows as changed
    Command::new("git")
        .args(["add", "app.py"])
        .current_dir(&dir)
        .output()
        .unwrap();
    // Commit so we have a clean baseline, then make it dirty again
    Command::new("git")
        .args(["commit", "-q", "-m", "init", "--no-verify"])
        .current_dir(&dir)
        .output()
        .unwrap();
    // Modify app.py to make it dirty again (add a comment to change content)
    let mut body2 = body.clone();
    body2.push_str("# modified\n");
    fs::write(dir.join("app.py"), &body2).unwrap();
    dir
}

fn modes_with(cq: Mode, cp: Mode) -> FeatureModes {
    FeatureModes {
        code_quality: cq,
        completion_proof: cp,
        ..Default::default()
    }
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
