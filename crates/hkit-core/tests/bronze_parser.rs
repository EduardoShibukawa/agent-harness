//! SPEC-H40 T02 frozen parser suite. RED first; never edit after `test(SPEC-H40 T02): RED`.
use hkit_core::{evaluate_pre_tool_use, Decision, HookDecision, PreToolInput};
use serde_json::{json, Value};

const ALTI: &str = "/Users/shibuka/Projetos/alti";
const DB: &str = "/Users/u/.local/share/opencode/opencode.db";
const HINT: &str = "Use absolute paths with read-list commands (`ls <path>`, `cat <path>`, `grep -r <pat> <path>`, `find <path> …`); `cd` and loops into Bronze are not allowed.";

fn eval(v: Value) -> Result<HookDecision, String> {
    let input: PreToolInput = serde_json::from_value(v).map_err(|e| e.to_string())?;
    Ok(evaluate_pre_tool_use(&input))
}
fn shell(cmd: &str) -> Result<HookDecision, String> {
    eval(json!({"tool_name": "Bash", "command": cmd, "host": null}))
}

// SPEC-H46:AC-1
#[test]
fn read_only_forms_allowed() -> Result<(), String> {
    let cmds = [
        format!("sqlite3 -readonly {DB} \".tables\" 2>&1"),
        format!("sqlite3 -readonly {DB} \".schema\" 2>/dev/null"),
        format!("sqlite3 -readonly {DB} \"select count(*) from t\" 2>&1"),
        format!("git --git-dir={ALTI}/.git log --oneline -5"),
        format!("git --git-dir {ALTI}/.git log"),
        format!("git --work-tree={ALTI} status"),
        format!("git --git-dir={ALTI}/.git --work-tree={ALTI} status"),
        format!("git --git-dir={ALTI}/.git log 2>&1"),
    ];
    for cmd in &cmds {
        let d = shell(cmd)?;
        assert_eq!(
            (d.decision, d.rule_id.as_str()),
            (Decision::Allow, "HG-PRE-OK"),
            "cmd={cmd}"
        );
    }
    Ok(())
}

#[test]
fn parser_writes_still_denied() -> Result<(), String> {
    let cmds = [
        format!("sqlite3 -readonly {DB} \".tables;\" 2>&1"),
        format!("sqlite3 -readonly {DB} \".schema t;\" 2>&1"),
        format!("sqlite3 {DB} \".tables\" 2>&1"),
        format!("git --git-dir={ALTI}/.git add x"),
        format!("git --work-tree {ALTI} commit -m x"),
        format!("git --git-dir={ALTI}/.git"),
        format!("git --git-dir={ALTI}/.git --work-tree=/tmp/ok commit -m x"),
        format!("git --work-tree=/tmp/ok --git-dir {ALTI}/.git add ."),
        format!("git --git-dir={ALTI}/.git log --output={ALTI}/x"),
    ];
    for cmd in &cmds {
        let d = shell(cmd)?;
        assert_eq!(d.decision, Decision::Deny, "cmd={cmd}");
    }
    Ok(())
}

// SPEC-H40:AC-3 — `cd`/`pushd`/`for` into Bronze keep deny and get the teaching hint.
#[test]
fn cd_and_loops_get_teaching_hint() -> Result<(), String> {
    let cmds = [
        format!("cd {ALTI}"),
        format!("cd {ALTI} && ls"),
        format!("pushd {ALTI}"),
        format!("for f in {ALTI}/*; do cat \"$f\"; done"),
        format!("for f in $(ls {ALTI}); do echo $f; done"),
    ];
    for cmd in &cmds {
        let d = shell(cmd)?;
        assert_eq!(
            (d.decision, d.rule_id.as_str()),
            (Decision::Deny, "HG-BRONZE-READONLY"),
            "cmd={cmd}"
        );
        assert_eq!(d.remediation.as_deref(), Some(HINT), "cmd={cmd}");
    }
    Ok(())
}

#[test]
fn other_denies_keep_their_hint() -> Result<(), String> {
    let d = shell(&format!("rm {ALTI}/x"))?;
    assert_eq!(d.decision, Decision::Deny);
    assert_ne!(d.remediation.as_deref(), Some(HINT));
    let d = shell("cd /tmp && ls")?;
    assert_eq!(d.decision, Decision::Allow);
    Ok(())
}

// SPEC-H46:AC-3
#[test]
fn bare_assignment_bypass_denied() -> Result<(), String> {
    let hinted = [
        format!("f={ALTI}/x; cat /dev/null > \"$f\""),
        format!("{{ f={ALTI}; }}; cat /dev/null > \"$f/x\""),
    ];
    const ASSIGN_HINT: &str = "Do not store a Bronze path in a shell variable; put the absolute path inline in a read-list command (cat /abs/path, ls /abs/dir).";
    for cmd in &hinted {
        let d = shell(cmd)?;
        assert_eq!(d.decision, Decision::Deny, "cmd={cmd}");
        assert_eq!(d.remediation.as_deref(), Some(ASSIGN_HINT), "cmd={cmd}");
    }
    let denied = [
        format!("export f={ALTI}/x; cat /dev/null > \"$f\""),
        format!("declare f={ALTI}/x; cat /dev/null > \"$f\""),
        format!("h(){{ local f={ALTI}/x; cat /dev/null > \"$f\"; }}; h"),
        format!("readonly f={ALTI}/x; cat /dev/null > \"$f\""),
    ];
    for cmd in &denied {
        let d = shell(cmd)?;
        assert_eq!(d.decision, Decision::Deny, "cmd={cmd}");
    }
    Ok(())
}

#[test]
fn assignment_without_bronze_unaffected() -> Result<(), String> {
    for cmd in ["X=/tmp/out; echo hi > \"$X\"", "X=1 cargo test -q"] {
        let d = shell(cmd)?;
        assert_eq!(d.decision, Decision::Allow, "cmd={cmd}");
    }
    Ok(())
}
