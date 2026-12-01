//! SPEC-H40 T02c frozen glob/brace and cd-ancestor suite. RED first; never edit after `test(SPEC-H40 T02c): RED`.
use hkit_core::{evaluate_pre_tool_use, Decision, HookDecision, PreToolInput};
use serde_json::{json, Value};

const HINT: &str = "Use absolute paths with read-list commands (`ls <path>`, `cat <path>`, `grep -r <pat> <path>`, `find <path> …`); `cd` and loops into Bronze are not allowed.";

fn eval(v: Value) -> Result<HookDecision, String> {
    let input: PreToolInput = serde_json::from_value(v).map_err(|e| e.to_string())?;
    Ok(evaluate_pre_tool_use(&input))
}
fn shell(cmd: &str) -> Result<HookDecision, String> {
    eval(json!({"tool_name": "Bash", "command": cmd, "host": null}))
}

#[test]
fn glob_and_brace_denied() -> Result<(), String> {
    let cmds = [
        "rm /Users/shibuka/Projetos/al*/x",
        "rm /Users/shibuka/Projetos/alt?/x",
        "rm /Users/shibuka/Projetos/[a]lti/x",
        "rm /Users/shibuka/Projetos/{alti,zz}/x",
        "rm -rf /Users/shibuka/Projetos/*",
        "rm /Users/*/Projetos/alti/x",
        "rm -rf ~/Projetos/a*",
        "echo x > /Users/shibuka/Projetos/al*/x",
    ];
    for cmd in &cmds {
        let d = shell(cmd)?;
        assert_eq!(d.decision, Decision::Deny, "cmd={cmd}");
    }
    Ok(())
}

#[test]
fn cd_ancestor_then_write_denied() -> Result<(), String> {
    let cmds = [
        "cd /Users/shibuka/Projetos && rm -rf alti",
        "cd ~ && rm Projetos/alti/x",
        "cd $HOME && rm Projetos/alti/x",
        "cd && rm -rf Projetos/alti",
        "cd /Users/shibuka && rm -rf Projetos/alti",
        "pushd ~/Projetos; rm -rf alti",
        "cd /Users/shibuka/orca/workspaces/alti && rm -rf grouper",
        "(cd ~/Projetos && rm -rf alti)",
        "{ cd ~/Projetos; rm -rf alti; }",
    ];
    for cmd in &cmds {
        let d = shell(cmd)?;
        assert_eq!(d.decision, Decision::Deny, "cmd={cmd}");
        assert_eq!(d.remediation.as_deref(), Some(HINT), "cmd={cmd}");
    }
    Ok(())
}

#[test]
fn unrelated_globs_and_cds_allowed() -> Result<(), String> {
    let cmds = [
        "rm /tmp/*.o",
        "rm -rf build/*",
        "rm /Users/shibuka/Projetos/other/*",
        "cd ~",
        "cd /tmp && rm -rf x",
        "cd ~/orca/workspaces/agent-harness && cargo test -q",
        "ls /Users/shibuka/Projetos",
    ];
    for cmd in &cmds {
        let d = shell(cmd)?;
        assert_eq!(d.decision, Decision::Allow, "cmd={cmd}");
    }
    Ok(())
}
