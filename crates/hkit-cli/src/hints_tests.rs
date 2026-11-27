//! Realistic host-payload contract tests for PostToolUse location matching.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::hints::match_locations;
use serde_json::json;
use std::path::Path;

type Location = (String, Option<u32>);

#[test]
fn match_locations_normalizes_claude_opencode_and_pi_payloads() {
    let repo = Path::new("/tmp/hkit-hints-repo");
    let cases: Vec<(serde_json::Value, Vec<Location>)> = vec![
        (
            json!({"tool_name": "Grep", "tool_response": {
                "filenames": ["/tmp/hkit-hints-repo/src/api.rs", "./src/app.ts"],
                "content": "src/api.rs:12:pub fn alpha() {}\nnotes.txt:1:skip"
            }}),
            vec![("src/api.rs".into(), Some(12)), ("src/app.ts".into(), None)],
        ),
        (
            json!({"tool_name": "grep", "output": concat!(
                "file: /tmp/hkit-hints-repo/src/lib.rs\n",
                "  Line 42: pub fn alpha() {}\n",
                "src/other.ts:17:const beta = () => 1;\n"
            )}),
            vec![
                ("src/lib.rs".into(), Some(42)),
                ("src/other.ts".into(), Some(17)),
            ],
        ),
        (
            json!({"tool_name": "grep", "text": "src/api.py:7: @router.get(\"/health\")\nREADME.md:3:not source"}),
            vec![("src/api.py".into(), Some(7))],
        ),
        (
            json!({"tool_name": "grep", "tool_response": concat!(
                "Found 46 matches\n",
                "/tmp/hkit-hints-repo/src/retriever.py:\n",
                "  Line 26: effective_overdue_cents: int\n",
                "  Line 122: effective_is_overdue\n",
            )}),
            vec![("src/retriever.py".into(), Some(26))],
        ),
    ];
    for (payload, expected) in cases {
        let got = match_locations(repo, &payload);
        assert_eq!(got, expected, "payload: {payload}");
    }
}

#[test]
fn read_and_shell_tools_never_consume_edit_hint_slots() {
    let (_guard, _env) = lock_hints_env();
    let dir = std::env::temp_dir().join(format!("hkit-hints-skip-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(dir.join("src"));
    let _ = std::fs::write(dir.join("src/a.rs"), "pub fn f() {}\n");
    for tool in ["read", "view_file", "shell", "bash"] {
        let payload = json!({
            "tool_name": tool,
            "session_id": "s1",
            "tool_input": {"path": "src/a.rs"}
        });
        assert!(
            crate::hints::build_post_hint(&dir, Some(&payload), &["src/a.rs".into()]).is_none(),
            "tool {tool} must not emit hints"
        );
        assert!(
            !crate::state_store::session_dir(&dir, "s1")
                .join("hints.json")
                .exists(),
            "tool {tool} must not claim a hint slot"
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

fn git_run(repo: &Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .args(["-c", "user.name=test", "-c", "user.email=test@example.com"])
        .args(args)
        .current_dir(repo)
        .output();
    assert!(
        out.as_ref().is_ok_and(|o| o.status.success()),
        "git {args:?} failed: {out:?}"
    );
}

#[test]
fn e2e_replay_filters_infra_routes_mass_commits_and_enforces_budget() {
    let (_guard, _env) = lock_hints_env();
    std::env::set_var("HKIT_HINTS", "both");
    let dir = std::env::temp_dir().join(format!("hkit-hints-e2e-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(dir.join("src"));
    let _ = std::fs::create_dir_all(dir.join("tests"));
    let _ = std::fs::create_dir_all(dir.join("docs"));

    let mut py = String::from(
        "from fastapi import APIRouter\nrouter = APIRouter(prefix=\"/v1\")\n@router.get(\"/health\")\ndef health():\n    return {\"ok\": True}\n\n@router.get(\"/overdue\")\ndef overdue_summary():\n    return {\"buckets\": []}\n",
    );
    for idx in 0..205 {
        py.push_str(&format!("# filler line {idx}\n"));
    }
    let _ = std::fs::write(dir.join("src/api.py"), &py);
    let _ = std::fs::write(
        dir.join("src/ui.ts"),
        "export async function loadOverdue() { return fetch(\"/v1/overdue\"); }\n",
    );
    let _ = std::fs::write(dir.join("tests/test_api.py"), "def test_overdue(): pass\n");

    git_run(&dir, &["init", "-q"]);
    git_run(&dir, &["add", "src/api.py", "tests/test_api.py"]);
    git_run(&dir, &["commit", "-q", "-m", "normal co-change"]);

    // Mass commit (> 20 files) touching src/api.py + docs/noise.md must be ignored.
    let _ = std::fs::write(dir.join("docs/noise.md"), "noise\n");
    for idx in 0..20 {
        let _ = std::fs::write(dir.join(format!("docs/extra_{idx:02}.md")), "extra\n");
    }
    let _ = std::fs::write(dir.join("src/api.py"), format!("{py}# mass edit\n"));
    git_run(&dir, &["add", "."]);
    git_run(&dir, &["commit", "-q", "-m", "mass migration"]);

    // 1. Read & shell via run_hook_post must not claim a hint slot (0 slots).
    for tool in ["read", "view_file", "shell", "bash"] {
        let p = json!({"tool_name": tool, "session_id": "sess_e2e", "tool_input": {"filePath": "src/api.py"}});
        let (dec, hint) = crate::hook_state::run_hook_post(&dir, None, true, Some(&p));
        assert_eq!(dec.decision, hkit_core::Decision::Allow);
        assert!(hint.is_none());
    }
    assert!(!crate::state_store::session_dir(&dir, "sess_e2e")
        .join("hints.json")
        .exists());

    // 2. OpenCode v2 grep response emits H1 search hint with /v1/overdue and NO /v1/health.
    let abs_api = dir.join("src/api.py").display().to_string();
    let grep_payload = json!({
        "tool_name": "grep",
        "session_id": "sess_e2e",
        "tool_input": {"pattern": "overdue_summary"},
        "tool_response": format!("Found 1 matches\n{abs_api}:\n  Line 8: def overdue_summary():\n")
    });
    let (_, search_hint) = crate::hook_state::run_hook_post(&dir, None, true, Some(&grep_payload));
    assert!(search_hint.is_some(), "grep must emit search hint");
    let Some(search_hint) = search_hint else {
        return;
    };
    assert_eq!(search_hint.kind, "search");
    assert!(
        search_hint.text.contains("/v1/overdue"),
        "got: {}",
        search_hint.text
    );
    assert!(
        !search_hint.text.contains("/health"),
        "infra route leaked: {}",
        search_hint.text
    );

    // 2b. Additional distinct grep searches beyond MAX_SEARCH_HINTS (2) must not starve H2 edit slots.
    for idx in 0..4 {
        let big = dir.join(format!("src/search_extra_{idx}.py"));
        let mut s = format!("def extra_search_{idx}():\n    return {idx}\n");
        for l in 0..205 {
            s.push_str(&format!("# line {l}\n"));
        }
        let _ = std::fs::write(&big, s);
        let abs_big = big.display().to_string();
        let gp = json!({
            "tool_name": "grep",
            "session_id": "sess_e2e",
            "tool_input": {"pattern": format!("extra_search_{idx}")},
            "tool_response": format!("Found 1 matches\n{abs_big}:\n  Line 1: def extra_search_{idx}():\n")
        });
        let _ = crate::hook_state::run_hook_post(&dir, None, true, Some(&gp));
    }

    // 3. Edit on src/api.py still gets H2 edit hint (because search was capped at 2) and suggests normal co-change + /v1/overdue consumer, never docs/noise.md.
    let edit_payload = json!({
        "tool_name": "edit",
        "session_id": "sess_e2e",
        "tool_input": {"filePath": "src/api.py"}
    });
    let (_, edit_hint) = crate::hook_state::run_hook_post(&dir, None, true, Some(&edit_payload));
    assert!(edit_hint.is_some(), "edit must emit edit hint");
    let Some(edit_hint) = edit_hint else {
        return;
    };
    assert_eq!(edit_hint.kind, "edit");
    assert!(
        edit_hint.text.contains("tests/test_api.py"),
        "got: {}",
        edit_hint.text
    );
    assert!(
        edit_hint.paths.iter().any(|p| p == "tests/test_api.py"),
        "partner paths must record suggested partner, got: {:?}",
        edit_hint.paths
    );
    assert!(
        !edit_hint.paths.iter().any(|p| p == "src/api.py"),
        "edited file itself must not shadow partner paths: {:?}",
        edit_hint.paths
    );
    assert!(crate::hints::is_noise_partner("docs/INDEX.md"));
    assert!(crate::hints::is_noise_partner("Makefile"));
    assert!(!crate::hints::is_noise_partner("src/copilot/charts.py"));
    assert!(!crate::hints::is_noise_partner(
        "tests/integration/test_ui_plain_language.py"
    ));
    assert!(
        edit_hint.text.contains("src/ui.ts"),
        "got: {}",
        edit_hint.text
    );
    assert!(
        !edit_hint.text.contains("docs/noise.md"),
        "mass commit leaked: {}",
        edit_hint.text
    );

    // 4. Duplicate edit is deduplicated; session cap enforces <= 6 hints, <= 1536B total, <= 400B/hint.
    let (_, dup) = crate::hook_state::run_hook_post(&dir, None, true, Some(&edit_payload));
    assert!(dup.is_none(), "duplicate edit hint must be deduplicated");
    for idx in 0..8 {
        let rel = format!("src/extra_{idx}.ts");
        let _ = std::fs::write(
            dir.join(&rel),
            "export async function call() { return fetch(\"/v1/overdue\"); }\n",
        );
        let p =
            json!({"tool_name": "edit", "session_id": "sess_e2e", "tool_input": {"filePath": rel}});
        if let (_, Some(h)) = crate::hook_state::run_hook_post(&dir, None, true, Some(&p)) {
            assert!(h.text.len() <= 400, "hint exceeded 400B: {}", h.text.len());
        }
    }
    let state: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(
            crate::state_store::session_dir(&dir, "sess_e2e").join("hints.json"),
        )
        .unwrap_or_default(),
    )
    .unwrap_or_default();
    let sess = &state["sessions"]["sess_e2e"];
    assert!(
        sess["count"].as_u64().unwrap_or(99) <= 6,
        "slot cap exceeded: {sess}"
    );
    assert!(
        sess["bytes"].as_u64().unwrap_or(9999) <= 1536,
        "byte cap exceeded: {sess}"
    );

    // 5. Observable warm-cache invariants: second pass leaves intel_cache.json bytes intact and reuses HEAD.
    let intel_bytes_before =
        std::fs::read(dir.join(".storage/intel_cache.json")).unwrap_or_default();
    assert!(!intel_bytes_before.is_empty());
    let _ = crate::codeintel::cached_facts_for_paths(&dir, &["src/api.py".into()]);
    let intel_bytes_after =
        std::fs::read(dir.join(".storage/intel_cache.json")).unwrap_or_default();
    assert_eq!(
        intel_bytes_before, intel_bytes_after,
        "warm cache hit must not rewrite intel_cache.json"
    );
    let co_cache: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(dir.join(".storage/co_change_git.json")).unwrap_or_default(),
    )
    .unwrap_or_default();
    let head = crate::git_head_sha(&dir);
    assert_eq!(co_cache["head"].as_str(), Some(head.as_str()));

    let _ = std::fs::remove_dir_all(&dir);
}

/// `(event, matcher, command, timeout)` for every hook group in a Claude-format template.
fn hook_groups(raw: &str, root: &str) -> Vec<(String, String, String, Option<u64>)> {
    let parsed: serde_json::Value = serde_json::from_str(raw).unwrap_or_default();
    let mut out = Vec::new();
    for (event, groups) in parsed[root].as_object().into_iter().flatten() {
        for group in groups.as_array().into_iter().flatten() {
            let matcher = group["matcher"].as_str().unwrap_or("").to_string();
            for hook in group["hooks"].as_array().into_iter().flatten() {
                out.push((
                    event.clone(),
                    matcher.clone(),
                    hook["command"].as_str().unwrap_or("").to_string(),
                    hook["timeout"].as_u64(),
                ));
            }
        }
    }
    out
}

#[test]
fn claude_settings_template_contract() {
    let raw = include_str!("../../../adapters/claude_settings.json");
    let groups = hook_groups(raw, "hooks");
    let tools = "Bash|Edit|Write|MultiEdit|NotebookEdit|Read|Grep|Glob";
    let has = |event: &str, matcher: &str, cmd: &str, timeout: u64| {
        groups
            .iter()
            .any(|(e, m, c, t)| e == event && m == matcher && c == cmd && *t == Some(timeout))
    };
    let pre = "hkit hook pre --host claude --require-harness-yaml";
    let post = "hkit hook post --host claude --require-harness-yaml";
    assert!(has("PreToolUse", tools, pre, 10));
    assert!(has("PreToolUse", "AskUserQuestion", pre, 5));
    assert!(has("PostToolUse", tools, post, 10));
    assert!(has("PostToolUseFailure", tools, post, 10));
    assert!(has("PostCompact", "", post, 5));
    assert!(has("SessionStart", "compact", post, 5));
    assert!(has(
        "Stop",
        "",
        "hkit hook stop --host claude --require-harness-yaml",
        15
    ));
    assert!(groups
        .iter()
        .all(|(_, _, c, _)| c.starts_with("hkit hook ") && c.contains("--require-harness-yaml")));
}

// SPEC-H16:AC-4
#[test]
fn antigravity_hooks_template_contract() {
    let raw = include_str!("../../../adapters/antigravity_hooks.json");
    let parsed: serde_json::Value = serde_json::from_str(raw).unwrap_or_default();
    let hkit = &parsed["hkit"];
    for (event, verb) in [
        ("PreToolUse", "pre"),
        ("PostToolUse", "post"),
        ("SessionStart", "post"),
        ("Stop", "stop"),
        ("PreInvocation", "post"),
    ] {
        let want = format!("hkit hook {verb} --host antigravity --require-harness-yaml");
        let entry = &hkit[event][0];
        let cmd = entry["command"]
            .as_str()
            .or_else(|| entry["hooks"][0]["command"].as_str());
        assert_eq!(cmd, Some(want.as_str()), "{event} command");
    }
}

#[test]
fn codex_hooks_template_is_frozen_and_schema_safe() {
    let raw = include_str!("../../../adapters/codex_hooks.json");
    let groups = hook_groups(raw, "hooks");
    let want = [
        (
            "PreToolUse",
            "",
            "hkit hook pre --host codex --require-harness-yaml",
        ),
        (
            "PostToolUse",
            "",
            "hkit hook post --host codex --require-harness-yaml",
        ),
        (
            "PostCompact",
            "",
            "hkit hook post --host codex --require-harness-yaml",
        ),
        (
            "Stop",
            "",
            "hkit hook stop --host codex --require-harness-yaml",
        ),
    ];
    assert_eq!(groups.len(), want.len(), "Codex has no PostToolUseFailure");
    for (event, matcher, cmd) in want {
        assert!(
            groups
                .iter()
                .any(|(e, m, c, _)| e == event && m == matcher && c == cmd),
            "{event} frozen command drifted (invalidates Codex trusted_hash)"
        );
    }
}

#[test]
fn broad_root_grep_is_skipped_from_search_hints() {
    let (_guard, _env) = lock_hints_env();
    let dir = std::env::temp_dir().join(format!("hkit-hints-rootgrep-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(dir.join("src"));
    let long_src = (0..220)
        .map(|i| format!("pub fn f{i}() {{}}\n"))
        .collect::<String>();
    let filenames: Vec<String> = (0..26).map(|i| format!("src/f{i}.rs")).collect();
    for f in &filenames {
        let _ = std::fs::write(dir.join(f), &long_src);
    }
    let root_grep = serde_json::json!({
        "session_id": "ses_rootgrep",
        "tool_name": "grep",
        "tool_input": {"path": ".", "pattern": "fn f"},
        "tool_response": {"filenames": filenames}
    });
    let (_, grep_hint) = crate::hook_state::run_hook_post(&dir, None, true, Some(&root_grep));
    assert!(
        grep_hint.is_none(),
        "broad root grep must not consume search slot"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

struct HintsEnvGuard(Option<std::ffi::OsString>);

impl Drop for HintsEnvGuard {
    fn drop(&mut self) {
        match &self.0 {
            Some(value) => std::env::set_var("HKIT_HINTS", value),
            None => std::env::remove_var("HKIT_HINTS"),
        }
    }
}

fn lock_hints_env() -> (std::sync::MutexGuard<'static, ()>, HintsEnvGuard) {
    let guard = crate::tests::ENV_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    (guard, HintsEnvGuard(std::env::var_os("HKIT_HINTS")))
}

fn hints_tmp_repo(tag: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("hkit-hints-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::create_dir_all(dir.join("src"));
    dir
}

// SPEC-H25:AC-4
#[test]
fn search_hints_are_the_default_and_edit_hints_need_both() {
    use hkit_core::{hint_mode, HintMode};
    assert_eq!(hint_mode(None), HintMode::Search);
    assert_eq!(hint_mode(Some("both")), HintMode::Both);
    assert_eq!(hint_mode(Some("edit")), HintMode::Edit);
    assert_eq!(hint_mode(Some("search")), HintMode::Search);
    assert_eq!(hint_mode(Some("bogus")), HintMode::Off);

    let (_guard, _env) = lock_hints_env();
    std::env::remove_var("HKIT_HINTS");
    let dir = hints_tmp_repo("ac4");
    let src = dir.join("src/overdue.py");
    let mut body = String::from(
        "from fastapi import APIRouter\nrouter = APIRouter(prefix=\"/v1\")\n@router.get(\"/overdue\")\ndef overdue_summary():\n    return {\"buckets\": []}\n",
    );
    for idx in 0..220 {
        body.push_str(&format!("# filler {idx}\n"));
    }
    let _ = std::fs::write(&src, &body);
    let abs = src.display().to_string();
    for tool in ["edit", "write"] {
        let payload = json!({
            "tool_name": tool,
            "session_id": format!("ac4-{tool}"),
            "tool_input": {"filePath": "src/overdue.py"}
        });
        assert!(
            crate::hints::build_post_hint(&dir, Some(&payload), &[]).is_none(),
            "{tool} must not hint by default"
        );
    }
    let grep = json!({
        "tool_name": "grep",
        "session_id": "ac4-grep",
        "tool_input": {"pattern": "overdue_summary"},
        "tool_response": format!("Found 1 matches\n{abs}:\n  Line 4: def overdue_summary():\n")
    });
    let hint = crate::hints::build_post_hint(&dir, Some(&grep), &[]);
    assert_eq!(
        hint.as_ref().map(|h| h.kind),
        Some("search"),
        "grep still hints"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

// SPEC-H26:AC-6
// SPEC-H25:AC-5 retired here: no reminder on a test-runner shell post.
#[test]
fn test_runner_shell_post_delivers_no_hint() {
    let (_guard, _env) = lock_hints_env();
    std::env::set_var("HKIT_HINTS", "both");
    let dir = hints_tmp_repo("ac6");
    let post = json!({
        "tool_name": "shell",
        "session_id": "ac6-shell",
        "tool_input": {"command": "uv run pytest -q"}
    });
    assert!(
        crate::hints::build_post_hint(&dir, Some(&post), &[]).is_none(),
        "test runner shell post must not deliver a hint"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

fn shell_search_fixture(tag: &str, name: &str) -> (std::path::PathBuf, String) {
    let dir = hints_tmp_repo(tag);
    let rel = format!("src/{name}.py");
    let src = format!("def {name}():\n    return 1\n{}", "# filler\n".repeat(205));
    let _ = std::fs::write(dir.join(&rel), &src);
    (dir, rel)
}

fn shell_search_payload(s: &str, c: &str, r: String) -> serde_json::Value {
    json!({"tool_name":"shell","session_id":s,"tool_input":{"command":c},"tool_response":r})
}

// SPEC-H29:AC-1
// SPEC-H29:AC-2
#[test]
fn shell_grep_pipeline_delivers_search_hint_with_line_count() {
    let (_guard, _env) = lock_hints_env();
    let (dir, rel) = shell_search_fixture("shellpipe", "search_extra_0");
    let abs = dir.join(&rel).display().to_string();
    let p = shell_search_payload(
        "s-pipe",
        "grep -rn extra_search_0 src | head -5",
        format!("{abs}:1:def extra_search_0():\n"),
    );
    let hint = crate::hints::build_post_hint(&dir, Some(&p), &[]);
    assert!(hint.as_ref().is_some_and(|h| h.kind == "search"));
    assert!(
        hint.as_ref().is_some_and(
            |h| h.text.contains("(207 lines)") && h.text.trim_end().ends_with(" lines)")
        ),
        "span line must end with the file line count"
    );
}

// SPEC-H29:AC-1
#[test]
fn broad_shell_grep_does_not_burn_a_search_slot() {
    let (_guard, _env) = lock_hints_env();
    let dir = hints_tmp_repo("shellbroad");
    let src = format!("pub fn f0() {{}}\n{}", "// filler\n".repeat(204));
    let abs: Vec<String> = (0..26)
        .map(|i| {
            let name = format!("src/f{i}.rs");
            let _ = std::fs::write(dir.join(&name), &src);
            dir.join(name).display().to_string()
        })
        .collect();
    let p = shell_search_payload(
        "s-broad",
        "grep -rn needle src",
        format!("{}\n", abs.join("\n")),
    );
    assert!(crate::hints::build_post_hint(&dir, Some(&p), &[]).is_none());
    assert!(!crate::state_store::session_dir(&dir, "s-broad")
        .join("hints.json")
        .exists());
    let grep = json!({
        "tool_name": "grep",
        "session_id": "s-broad",
        "tool_input": {"pattern": "needle", "path": "src"},
        "tool_response": format!("{}:1:pub fn f0() {{\n", abs[0])
    });
    let hint = crate::hints::build_post_hint(&dir, Some(&grep), &[]);
    assert!(hint.is_some(), "tool grep must still deliver a hint");
}

// SPEC-H29:AC-1
#[test]
fn shell_search_guards_reject_unsafe_and_listing_commands() {
    let (_guard, _env) = lock_hints_env();
    let (dir, rel) = shell_search_fixture("shellguard", "rusty");
    let abs = dir.join(&rel).display().to_string();
    let response = format!("{abs}:1:def rusty():\n");
    for (idx, cmd) in [
        "grep -n rusty src/rusty.py > out.txt",
        "grep -n rusty $(ls)",
        "rg --files",
        "grep -l rusty src",
        "sed -n 1,5p src/rusty.py",
        "cat src/rusty.py && grep -n rusty src/rusty.py",
        "grep -n rusty src 2>err.txt",
        "grep -n rusty src &>out",
    ]
    .into_iter()
    .enumerate()
    {
        let p = shell_search_payload(&format!("s-guard-{idx}"), cmd, response.clone());
        assert!(
            crate::hints::build_post_hint(&dir, Some(&p), &[]).is_none(),
            "{cmd} must not hint"
        );
    }
    let p = shell_search_payload("s-quoted", "rg -n \"-> Option<\" src", response.clone());
    let hint = crate::hints::build_post_hint(&dir, Some(&p), &[]);
    assert!(
        hint.as_ref().is_some_and(|h| h.kind == "search"),
        "quoted redirect-like pattern must search"
    );
    for (idx, cmd) in [
        "grep -rn rusty src 2>/dev/null | head -5",
        "rg -n rusty src 2>&1",
    ]
    .into_iter()
    .enumerate()
    {
        let p = shell_search_payload(&format!("s-redir-{idx}"), cmd, response.clone());
        let hint = crate::hints::build_post_hint(&dir, Some(&p), &[]);
        assert!(
            hint.as_ref().is_some_and(|h| h.kind == "search"),
            "{cmd} must search"
        );
    }
}
