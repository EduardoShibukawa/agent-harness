//! SPEC-H40 T02d frozen ancestor/glob suite. RED first; never edit after `test(SPEC-H40 T02d): RED`.
use hkit_core::{evaluate_pre_tool_use, Decision, HookDecision, PreToolInput};
use serde_json::{json, Value};

fn eval(v: Value) -> Result<HookDecision, String> {
    let input: PreToolInput = serde_json::from_value(v).map_err(|e| e.to_string())?;
    Ok(evaluate_pre_tool_use(&input))
}
fn shell(cmd: &str) -> Result<HookDecision, String> {
    eval(json!({"tool_name": "Bash", "command": cmd, "host": null}))
}
fn expect_all(cmds: &[&str], want: Decision) -> Result<(), String> {
    for cmd in cmds {
        let d = shell(cmd)?;
        assert_eq!(d.decision, want, "cmd={cmd}");
    }
    Ok(())
}

#[test]
fn ancestor_writes_denied() -> Result<(), String> {
    expect_all(
        &[
            "rm -rf ~",
            "rm -rf ~/",
            "rm -rf /",
            "rm -rf $HOME",
            "rm -rf /Users/shibuka",
            "rm -rf /Users/shibuka/Projetos",
            "rm -rf ~/Projetos",
            "mv /Users/shibuka/Projetos /tmp/p",
            "rm -rf /Users/shibuka/orca/workspaces/alti",
            "rm -rf ~/.claude",
            "rm -rf ~/.claude/",
            "mv ~/.gemini ~/gem-old",
            "rm -rf ~/.gemini/antigravity-cli",
            "rm -rf ~/.pi",
            "rm -rf ~/.pi/agent",
            "chmod -R 000 ~/.claude",
            "cp x ~",
            "rm -rf .claude",
            "rsync -a --delete /tmp/empty/ ~/.claude/",
        ],
        Decision::Deny,
    )
}

#[test]
fn find_on_ancestor_with_action_denied() -> Result<(), String> {
    expect_all(
        &[
            "find ~ -delete",
            "find ~/.claude -name '*.jsonl' -delete",
            "find / -exec rm {} \\;",
            "find ~/Projetos -execdir rm {} +",
            "find ~ -ok rm {} \\;",
        ],
        Decision::Deny,
    )
}

#[test]
fn relative_entry_globs_denied() -> Result<(), String> {
    expect_all(
        &[
            "rm ~/.claude/proj*/p/x.jsonl",
            "rm -rf ~/.cla*",
            "rm -rf ~/.claude/*",
            "rm ~/x/opencode.d?",
            "rm ~/.pi/agent/sess*/x",
            "rm -rf ~/.gemini/*/brain",
            "rm -rf ~/.gemini/antigravity-cli/br[a]in",
            "rm -rf ~/{.claude,tmp}/projects",
            "rm -rf ~/*/projects",
        ],
        Decision::Deny,
    )
}

#[test]
fn reads_and_unrelated_allowed() -> Result<(), String> {
    expect_all(
        &[
            "ls ~",
            "ls -la ~/.claude",
            "du -sh ~",
            "find ~ -name x.md",
            "cat ~/.claude/settings.json",
            "rm -rf ~/.claude/cache",
            "cd ~",
            "cp x ~/notes.txt",
            "rm -rf /tmp/x",
            "mkdir -p ~/work/new",
            "rm -rf build/*",
            "rm /tmp/*.o",
        ],
        Decision::Allow,
    )
}
