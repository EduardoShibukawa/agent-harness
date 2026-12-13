//! SPEC-H58: the two inline forms that `main` denies by mistake stay allowed, and
//! nothing that `main` denies becomes allowed.
use hkit_core::{evaluate_pre_tool_use, Decision, HookDecision, PreToolInput};
use serde_json::json;

fn shell(cmd: &str) -> Result<HookDecision, String> {
    let input: PreToolInput = serde_json::from_value(json!({
        "tool_name": "Bash",
        "command": cmd,
        "host": null
    }))
    .map_err(|e| e.to_string())?;
    Ok(evaluate_pre_tool_use(&input))
}

// SPEC-H58:AC-1
#[test]
fn h58_false_denies_are_allowed() -> Result<(), String> {
    let cmds = [
        // os.path.join with a bare base and one safe relative component.
        "python3 -c \"import os; os.path.join(inp, 'a.csv')\"",
        // The `=` before `//` inside a sed script is substitution text, not the root.
        "sig(){ printf \"sha256=$1\"; }; echo \"$(sig x)\" | sed 's/sha256=//'",
    ];
    for cmd in cmds {
        let d = shell(cmd)?;
        assert_eq!(d.decision, Decision::Allow, "still denied: {cmd}");
    }
    Ok(())
}

// SPEC-H58:AC-2
#[test]
fn h58_already_allowed_forms_stay_allowed() -> Result<(), String> {
    let cmds = [
        "python3 -c \"p = base + '/items'\"",
        "python3 -c \"p = d + '/wal.log'\"",
        "node -e \"const c = hex.match(/\\w\\w/g)\"",
        "node -e \"lum(hex)\"",
        "python3 - <<'PY'\nimport tempfile\nd = tempfile.mkdtemp()\np = d + \"/wal.log\"\nopen(p, \"w\").write(\"x\")\nPY",
    ];
    for cmd in cmds {
        let d = shell(cmd)?;
        assert_eq!(d.decision, Decision::Allow, "newly denied: {cmd}");
    }
    Ok(())
}

// SPEC-H58:AC-3
#[test]
fn h58_denies_name_their_trigger() -> Result<(), String> {
    let cases = [
        (
            "python3 -c \"import os; os.path.join('/tmp', 'a.csv')\"",
            "os.path.join",
            "concatenation",
        ),
        (
            "M=/Users/shibuka/.claude/projects; cat $M/x",
            "shell segment",
            "shell variable",
        ),
    ];
    for (cmd, reason, rewrite) in cases {
        let d = shell(cmd)?;
        assert_eq!(d.decision, Decision::Deny, "allowed: {cmd}");
        assert!(d.reason.contains(reason), "reason misses {reason}: {cmd}");
        let hint = d.remediation.clone().unwrap_or_default();
        assert!(
            hint.contains(rewrite),
            "remediation misses {rewrite}: {cmd}"
        );
        // A hint teaches the rewrite; it never names a protected path.
        for text in [&d.reason, &hint] {
            assert!(!text.contains("/Users/"), "hint names a path: {cmd}");
            assert!(!text.contains("shibuka"), "hint names a path: {cmd}");
        }
    }
    Ok(())
}

// SPEC-H58:AC-5
#[test]
fn h58_known_gaps_keep_the_measured_decision() -> Result<(), String> {
    // Section 7 lists these as open gaps. Allow is their measured decision today; a change
    // here is a Bronze relaxation and must update section 7 and the cross-model review.
    let cmds = [
        "python3 -c \"p = home + '/alti/x.csv'\"",
        "python3 -c \"p = home + '/grouper/x'\"",
        "python3 -c \"p = '{}/x'.format(d)\"",
        "python3 -c \"p = '%s/x' % d\"",
        "python3 -c \"from pathlib import Path; p = Path(home) / 'alti' / 'x'\"",
    ];
    for cmd in cmds {
        let d = shell(cmd)?;
        assert_eq!(
            d.decision,
            Decision::Allow,
            "gap closed without a spec: {cmd}"
        );
    }
    Ok(())
}

// SPEC-H58:AC-4
#[test]
fn h58_join_and_sed_denials_hold() -> Result<(), String> {
    let cmds = [
        // Two non-literal arguments name nothing the gate can resolve.
        "python3 -c \"import os; os.path.join(a, b)\"",
        // A literal that is absolute too.
        "python3 -c \"import os; os.path.join(inp, '/alti/x')\"",
        // A literal that equals a protected component.
        "python3 -c \"import os; os.path.join(home, 'Projetos', 'alti', 'x')\"",
        // A `w` command inside the sed script.
        "sed -i 's/a/b/w /Users/shibuka/Projetos/alti/x' notes.md",
        // A protected path as the sed target.
        "sed -i 's/a/b/' /Users/shibuka/Projetos/alti/x.md",
        // Cross-model review 2026-12-12: a double-quoted `\x2e` reaches python as `..`,
        // so the literal must stay denied after tokenization.
        "python3 -c \"import os; os.path.join(inp, 'a\\x2e\\x2e')\"",
        // Python joins adjacent literals: `'.' '.'` is `..`.
        "python3 -c \"import os; os.path.join(inp, '.' '.')\"",
        // Cross-model review 2026-12-12: a `sed`-named argument must not exempt the next
        // glob path, and `*` is not a sed delimiter.
        "rm -rf sed s*/../../../../../.pi/agent/sess*ns/*",
        "truncate -s 0 sed s*/../../../../../.local/sh*re/opencode/opencode.d*",
        // T04: an empty join literal is a bare separator (`inp/`), not a safe component,
        // so `rmtree` would delete the protected directory itself.
        "python3 -c \"import shutil, os; shutil.rmtree(os.path.join(inp, ''))\"",
    ];
    for cmd in cmds {
        let d = shell(cmd)?;
        assert_eq!(d.decision, Decision::Deny, "allowed: {cmd}");
    }
    Ok(())
}
