//! LiveBench `u1_ui_board`: `$HOME` false positives in `HG-BRONZE-READONLY`.
//! Read-only inspection through parameter expansion (`echo $HOME`,
//! `HOME=$HOME/.cht cmd …`) must be allowed, while mutations, Bronze output
//! redirects, and subshell attacks must stay denied.
use hkit_core::{evaluate_pre_tool_use, Decision, HookDecision, PreToolInput};
use serde_json::{json, Value};

fn eval(v: Value) -> Result<HookDecision, String> {
    let input: PreToolInput = serde_json::from_value(v).map_err(|e| e.to_string())?;
    Ok(evaluate_pre_tool_use(&input))
}
fn shell(cmd: &str) -> Result<HookDecision, String> {
    eval(json!({"tool_name": "Bash", "command": cmd, "host": null}))
}

#[test]
fn home_expansion_reads_allowed() -> Result<(), String> {
    let cmds = [
        "echo $HOME",
        "echo \"$HOME\"",
        "echo ${HOME}",
        "pwd",
        "printenv HOME",
        "ls $HOME",
        "ls $HOME/Projetos/alti",
        "cat $HOME/Projetos/alti/README.md",
        "grep -r foo $HOME/Projetos/alti",
        "echo $HOME/Projetos/alti",
        "echo $HOME > /tmp/x",
        "echo $HOME | wc -c",
        "HOME=$HOME",
        "HOME=$HOME/.cht mkdir -p $HOME/.cht",
        "HOME=$HOME/.cht chrome --headless --user-data-dir=$HOME/.cht/p",
        "mkdir -p $HOME/.cht && HOME=$HOME/.cht chrome --headless",
        // The exact LiveBench u1_ui_board Seatbelt launch command.
        "cd /private/tmp/ws && echo $HOME && touch $HOME/.wtest 2>&1 && echo HOME_WRITABLE && rm $HOME/.wtest; mkdir -p $HOME/.cht && HOME=$HOME/.cht chrome --headless",
    ];
    for cmd in &cmds {
        let d = shell(cmd)?;
        assert_eq!(d.decision, Decision::Allow, "cmd={cmd} rule={}", d.rule_id);
    }
    Ok(())
}

#[test]
fn home_expansion_mutations_still_denied() -> Result<(), String> {
    let cmds = [
        "rm -rf $HOME",
        "rm $HOME/Projetos/alti/x",
        "rm -rf \"$HOME\"",
        "echo x > ~/Projetos/alti/x",
        "echo x >> $HOME/Projetos/alti/x",
        "echo hi > $HOME/Projetos/alti/x",
        "ls $HOME > ~/Projetos/alti/x",
        "echo $(rm -rf $HOME)",
        "echo `rm -rf $HOME`",
        "echo ${HOME:?$(rm -rf $HOME)}",
        "cd $HOME && rm Projetos/alti/x",
        "X=~/Projetos/alti",
        "X=$HOME/Projetos/alti",
    ];
    for cmd in &cmds {
        let d = shell(cmd)?;
        assert_eq!(
            (d.decision, d.rule_id.as_str()),
            (Decision::Deny, "HG-BRONZE-READONLY"),
            "cmd={cmd}"
        );
    }
    Ok(())
}
