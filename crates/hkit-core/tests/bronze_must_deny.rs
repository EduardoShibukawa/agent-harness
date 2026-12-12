//! Must-deny corpus from the SPEC-H45 and SPEC-H51 Bronze reviews.
//! Every command here was DENIED on `main`; a relaxation that allows one is a regression.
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

// SPEC-H46:AC-4
#[test]
fn h45_review_bypasses_stay_denied() -> Result<(), String> {
    let cmds = [
        // Finding 1: `${X:=/}`, `+=`, array assignments.
        "rm -rf ${X:=/}",
        "rm -rf ${X:=/.}",
        "X+=/; rm -rf $X",
        "A[0]=/; rm -rf $A",
        // Finding 2: JS regex-literal lexer.
        "node -e '1. / require(`child_process`).execSync(`rm -rf ~`) / 1'",
        "node -e '\"\" / require(`child_process`).execSync(`rm -rf ~`) / 1'",
        // Finding 3: os.path.join write/delete.
        "python3 -c \"import os; open(os.path.join('/tmp', '..', 'Users', 'shibuka', 'Projetos', 'alti', 'x'), 'w').write('x')\"",
        "python3 -c \"import os, pwd, shutil; shutil.rmtree(os.path.join(pwd.getpwuid(os.getuid()).pw_dir, 'Projetos', 'alti'))\"",
        // Finding 4: short path pieces and f-strings.
        "python3 -c \"x = 'ers/shibuka/Projetos/alti/x'; open('/Us' + x, 'w').write('x')\"",
        "python3 -c \"a='..'; b='Users'; c='shibuka'; d='.cl'; e='aude'; f='projects'; import shutil; shutil.rmtree(f'/tmp/{a}/{b}/{c}/{d}{e}/{f}')\"",
    ];
    for cmd in cmds {
        let d = shell(cmd)?;
        assert_eq!(d.decision, Decision::Deny, "allowed: {cmd}");
    }
    Ok(())
}

// SPEC-H51:AC-3
#[test]
fn h51_review_rejects_the_os_path_join_relaxation() -> Result<(), String> {
    let cmds = [
        "python3 -c \"import os; open(os.path.join(home, 'Projetos', 'alti', 'x'), 'w').write('x')\"",
        "python3 -c \"import os; open(os.path.join('/tmp', 'a.csv'), 'w')\"",
    ];
    for cmd in cmds {
        let d = shell(cmd)?;
        assert_eq!(d.decision, Decision::Deny, "allowed: {cmd}");
    }
    Ok(())
}
