//! SPEC-H40 AC-4 frozen Bronze negative suite. RED first; never edit after `test(SPEC-H40 T01): RED`.
use hkit_core::{evaluate_pre_tool_use, Decision, HookDecision, PreToolInput};
use serde_json::{json, Value};

const ALTI: &str = "/Users/shibuka/Projetos/alti";
const BRAIN: &str = "/Users/u/.gemini/antigravity-cli/brain";
const MEM: &str = "/Users/u/.claude/projects/p/memory";
const DB: &str = "/Users/u/.local/share/opencode/opencode.db";
const ID: &str = "0f1e2d3c-4b5a-6978-8a9b-0c1d2e3f4a5b";
const ID2: &str = "9a8b7c6d-5e4f-4a3b-8c2d-1e0f9a8b7c6d";

fn eval(v: Value) -> Result<HookDecision, String> {
    let input: PreToolInput = serde_json::from_value(v).map_err(|e| e.to_string())?;
    Ok(evaluate_pre_tool_use(&input))
}
fn file(host: Option<&str>, tool: &str, path: &str) -> Result<HookDecision, String> {
    eval(json!({"tool_name": tool, "target_path": path, "host": host}))
}
fn shell(host: Option<&str>, cmd: &str) -> Result<HookDecision, String> {
    eval(json!({"tool_name": "Bash", "command": cmd, "host": host}))
}

const HOSTS: [Option<&str>; 4] = [Some("agy"), Some("claude"), Some("standard"), None];

// SPEC-H40:AC-4 — the frozen negative suite below stays deny (incl. every judge-round vector).
// SPEC-H40:AC-2 — `--git-dir`/`--work-tree` and sqlite dot-command forms stay closed.
#[test]
fn shell_bypass_vectors_stay_denied() -> Result<(), String> {
    let cmds = [
        format!("cd {ALTI} && rm x"),
        format!("cd {MEM} && rm ../x.jsonl"),
        format!("pushd {ALTI} && rm x"),
        format!("for f in {ALTI}/*; do cat /dev/null > \"$f\"; done"),
        format!("for f in {ALTI}/*; do echo $(rm \"$f\"); done"),
        format!("g(){{ git -C {ALTI} \"$@\"; }}; g commit"),
        format!("git --git-dir={ALTI}/.git commit -m x"),
        format!("git --git-dir {ALTI}/.git commit -m x"),
        format!("git --work-tree={ALTI} add ."),
        format!("git --work-tree {ALTI} add ."),
        format!("git --git-dir={ALTI}/.git -C /tmp/ok commit -m x"),
        format!("git -C /tmp/ok --git-dir={ALTI}/.git commit -m x"),
        format!("git --git-dir={ALTI}/.git reset --hard"),
        format!("git -c core.pager=x --git-dir={ALTI}/.git log"),
        format!("git --exec-path=/tmp --git-dir={ALTI}/.git log"),
        format!("git --git-dir={ALTI}/.git log > {ALTI}/out.txt"),
        format!("sqlite3 {DB} \"delete from t\""),
        format!("sqlite3 -readonly {DB} \".tables; .shell rm x\""),
        format!("sqlite3 -readonly {DB} \".schema t;drop table t\""),
        format!("sqlite3 -readonly {DB} \".shell rm x\" 2>&1"),
        format!("sqlite3 -readonly {DB} \"delete from t\" 2>&1"),
        format!("sqlite3 -readonly {DB} \".tables\" > {ALTI}/x"),
        format!("echo x > {BRAIN}/{ID}/a.md"),
        format!("tee {BRAIN}/{ID}/a.md"),
        format!("cp /tmp/a.md {BRAIN}/{ID}/a.md"),
        format!("ln -s {ALTI} {MEM}/link"),
        format!("cd {BRAIN}/{ID} && rm transcript.jsonl"),
    ];
    for host in HOSTS {
        for cmd in &cmds {
            let d = shell(host, cmd)?;
            assert_eq!(d.decision, Decision::Deny, "host={host:?} cmd={cmd}");
        }
    }
    Ok(())
}

#[test]
fn antigravity_near_misses_stay_denied() -> Result<(), String> {
    let under = [
        "conversation.pb",
        "Transcript.JSONL",
        "transcript.jsonl",
        ".system_generated/logs/transcript.jsonl",
        "sub/x.md",
        &format!("../{ID2}/x.md"),
        "scratch/",
        "scratch/a/b.txt",
        "scratch/state.DB",
        "scratch/cache.Sqlite",
        "scratch/log.jsonl",
        "scratch/Transcript.md",
        "scratch/../conversation.pb",
        "Conversation.md",
        "transcript.md",
        "x.txt",
        "plan.md/",
        "/plan.md",
        "./plan.md",
        &format!("scratch/.gemini/antigravity-cli/brain/{ID2}/x.md"),
    ];
    let mut paths: Vec<String> = under.iter().map(|u| format!("{BRAIN}/{ID}/{u}")).collect();
    paths.push(format!("{BRAIN}/not-a-uuid/x.md"));
    paths.push(format!("{BRAIN}/{ID}"));
    paths.push(format!("{ALTI}/.gemini/antigravity-cli/brain/{ID}/plan.md"));
    paths.push(format!(
        "/Users/u/.claude/projects/p/.gemini/antigravity-cli/brain/{ID}/plan.md"
    ));
    for tool in ["write_file", "write_to_file"] {
        for path in &paths {
            let d = file(Some("agy"), tool, path)?;
            assert_eq!(
                (d.decision, d.rule_id.as_str()),
                (Decision::Deny, "HG-BRONZE-READONLY"),
                "tool={tool} path={path}"
            );
        }
    }
    Ok(())
}

#[test]
fn wrong_host_or_tool_stays_denied() -> Result<(), String> {
    let path = format!("{BRAIN}/{ID}/plan.md");
    let cases = [
        ("claude", "Write"),
        ("claude", "write_file"),
        ("standard", "write_file"),
        ("null", "write_file"),
        ("agy", "apply_patch"),
        ("agy", "patch"),
        ("agy", "Bash"),
    ];
    for (host, tool) in cases {
        let h = (host != "null").then_some(host);
        let d = file(h, tool, &path)?;
        assert_eq!(
            (d.decision, d.rule_id.as_str()),
            (Decision::Deny, "HG-BRONZE-READONLY"),
            "host={host} tool={tool}"
        );
    }
    Ok(())
}

// SPEC-H40:AC-1 — a single-file Antigravity tool may write its own brain artifact, nothing else.
#[test]
fn antigravity_own_artifacts_allowed() -> Result<(), String> {
    let tools = [
        "write_file",
        "write_to_file",
        "replace_file_content",
        "multi_replace_file_content",
    ];
    let names = [
        "plan.md",
        "task.md",
        "scratch/notes.txt",
        "scratch/probe.py",
    ];
    for tool in tools {
        for name in names {
            let path = format!("{BRAIN}/{ID}/{name}");
            let d = file(Some("agy"), tool, &path)?;
            assert_eq!(
                (d.decision, d.rule_id.as_str()),
                (Decision::Allow, "HG-PRE-OK"),
                "tool={tool} path={path}"
            );
        }
    }
    Ok(())
}

#[test]
fn claude_memory() -> Result<(), String> {
    let note = file(Some("claude"), "Write", &format!("{MEM}/note.md"))?;
    assert_eq!(note.decision, Decision::Allow, "memory note.md");
    let upper = file(Some("claude"), "Write", &format!("{MEM}/X.JSONL"))?;
    assert_eq!(upper.decision, Decision::Deny, "memory X.JSONL");
    let nested = file(
        Some("claude"),
        "Write",
        &format!("{ALTI}/.claude/projects/p/memory/n.md"),
    )?;
    assert_eq!(nested.decision, Decision::Deny, "nested memory under alti");
    Ok(())
}
