//! SPEC-H40 T02b frozen home-form suite. RED first; never edit after `test(SPEC-H40 T02b): RED`.
use hkit_core::{evaluate_pre_tool_use, Decision, HookDecision, PreToolInput};
use serde_json::{json, Value};

const H: &str = "~/Projetos/alti";
const G: &str = "~/orca/workspaces/alti/grouper";

fn eval(v: Value) -> Result<HookDecision, String> {
    let input: PreToolInput = serde_json::from_value(v).map_err(|e| e.to_string())?;
    Ok(evaluate_pre_tool_use(&input))
}
fn shell(cmd: &str) -> Result<HookDecision, String> {
    eval(json!({"tool_name": "Bash", "command": cmd, "host": null}))
}

#[test]
fn home_forms_denied() -> Result<(), String> {
    let cmds = [
        format!("rm {H}/x"),
        format!("rm {H}"),
        format!("rm -rf {H}/"),
        format!("rm $HOME{}/x", &H[1..]),
        format!("rm ${{HOME}}{}/x", &H[1..]),
        format!("rm \"$HOME{}/x\"", &H[1..]),
        format!("rm \"$HOME\"{}/x", &H[1..]),
        format!("rm \"{H}/x\""),
        format!("rm ~shibuka{}/x", &H[1..]),
        format!("cd {H} && rm x"),
        format!("git -C {H} commit -m x"),
        format!("git --git-dir={H}/.git commit -m x"),
        format!("echo x > {H}/x"),
        format!("echo x >> $HOME{}/x", &H[1..]),
        format!("tee {H}/x"),
        format!("cp /tmp/a {H}/x"),
        format!("rm {G}/x"),
    ];
    for cmd in &cmds {
        let d = shell(cmd)?;
        assert_eq!(d.decision, Decision::Deny, "cmd={cmd}");
    }
    Ok(())
}

#[test]
fn home_form_file_tool_denied() -> Result<(), String> {
    let d = eval(json!({
        "tool_name": "Write",
        "target_path": format!("{H}/x.txt"),
        "host": "claude"
    }))?;
    assert_eq!(
        (d.decision, d.rule_id.as_str()),
        (Decision::Deny, "HG-BRONZE-READONLY")
    );
    Ok(())
}

#[test]
fn home_form_reads_allowed() -> Result<(), String> {
    let cmds = [
        format!("ls {H}"),
        format!("cat {H}/README.md"),
        format!("grep -r foo {H}"),
        format!("git -C {H} log --oneline -3"),
        "rm ~/other/x".to_string(),
        format!("rm ~bob{}/x", &H[1..]),
    ];
    for cmd in &cmds {
        let d = shell(cmd)?;
        assert_eq!(d.decision, Decision::Allow, "cmd={cmd}");
    }
    Ok(())
}
