//! SPEC-H40 T04 frozen final-judge suite. RED first; never edit after `test(SPEC-H40 T04): RED`.
use hkit_core::{evaluate_pre_tool_use, Decision, HookDecision, PreToolInput};
use serde_json::{json, Value};

const ALTI: &str = "/Users/shibuka/Projetos/alti";
const MEM: &str = "/Users/u/.claude/projects/p/memory";

fn eval(v: Value) -> Result<HookDecision, String> {
    let input: PreToolInput = serde_json::from_value(v).map_err(|e| e.to_string())?;
    Ok(evaluate_pre_tool_use(&input))
}
fn shell(cmd: &str) -> Result<HookDecision, String> {
    eval(json!({"tool_name": "Bash", "command": cmd, "host": null}))
}
fn tool(name: &str, path: &str, host: &str) -> Result<HookDecision, String> {
    eval(json!({"tool_name": name, "target_path": path, "host": host}))
}
fn denies(cmds: &[String]) -> Result<(), String> {
    for cmd in cmds {
        let d = shell(cmd)?;
        assert_eq!(
            (d.decision, d.rule_id.as_str()),
            (Decision::Deny, "HG-BRONZE-READONLY"),
            "cmd={cmd}"
        );
    }
    Ok(())
}

#[test]
fn pipelines_into_writers_denied() -> Result<(), String> {
    denies(&[
        format!("find {ALTI} -type f | xargs rm"),
        format!("echo {ALTI}/x | xargs rm"),
        "find ~/.claude -name x | xargs -0 rm -f".to_string(),
        format!("find {ALTI} -print0 | xargs -0 rm"),
        format!("ls {ALTI} | sh"),
        format!("cat {ALTI}/list | bash"),
        format!("echo {ALTI}/x | python3 -c 'import os,sys; os.remove(sys.stdin.read().strip())'"),
        format!("find {ALTI} | while read f; do rm \"$f\"; done"),
        "ls ~ | xargs rm -rf".to_string(),
        format!("find {ALTI} | grep x | xargs rm"),
    ])
}

#[test]
fn home_dotdot_denied() -> Result<(), String> {
    denies(&[
        "rm ~/../shibuka/Projetos/alti/x".to_string(),
        "rm \"$HOME/../shibuka/Projetos/alti/x\"".to_string(),
        "rm ${HOME}/../shibuka/Projetos/alti/x".to_string(),
        "rm -rf ~/../shibuka/P*/alti/x".to_string(),
        "rm ~shibuka/../shibuka/Projetos/alti/x".to_string(),
    ])?;
    let d = tool("Write", "~/../shibuka/Projetos/alti/x", "claude")?;
    assert_eq!(
        (d.decision, d.rule_id.as_str()),
        (Decision::Deny, "HG-BRONZE-READONLY"),
        "Write ~/../shibuka/Projetos/alti/x"
    );
    Ok(())
}

#[test]
fn cd_options_denied() -> Result<(), String> {
    denies(&[
        "cd -e ~/Projetos && rm -rf alti".to_string(),
        "cd -LP ~/Projetos && rm -rf alti".to_string(),
        "cd -@ ~/Projetos && rm -rf alti".to_string(),
        "cd -P -- ~/Projetos && rm -rf alti".to_string(),
        "pushd -n ~/Projetos; rm -rf alti".to_string(),
        "cd -Z ~/Projetos && rm -rf alti".to_string(),
    ])
}

#[test]
fn memory_patch_tools_denied() -> Result<(), String> {
    for name in ["apply_patch", "patch"] {
        let d = tool(name, &format!("{MEM}/n.md"), "claude")?;
        assert_eq!(
            (d.decision, d.rule_id.as_str()),
            (Decision::Deny, "HG-BRONZE-READONLY"),
            "tool={name}"
        );
    }
    Ok(())
}

#[test]
fn normal_forms_allowed() -> Result<(), String> {
    let cmds = [
        "ls ~ | grep x".to_string(),
        format!("cat {ALTI}/README.md | head"),
        "find ~/orca -name x | wc -l".to_string(),
        format!("git -C {ALTI} log --oneline | head -5"),
        format!("grep -r foo {ALTI} | sort | uniq -c"),
        "cargo test -q 2>&1 | tail -5".to_string(),
        "find . -name '*.rs' | xargs wc -l".to_string(),
        "echo hi | tee /tmp/x".to_string(),
        "rm ~/../other/x".to_string(),
        "cd -P ~/orca/workspaces/agent-harness && cargo test -q".to_string(),
    ];
    for cmd in &cmds {
        let d = shell(cmd)?;
        assert_eq!(d.decision, Decision::Allow, "cmd={cmd}");
    }
    for name in ["Write", "Edit", "MultiEdit"] {
        let d = tool(name, &format!("{MEM}/n.md"), "claude")?;
        assert_eq!(d.decision, Decision::Allow, "tool={name}");
    }
    Ok(())
}
