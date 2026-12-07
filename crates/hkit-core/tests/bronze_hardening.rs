//! Regression suite for the SPEC-H40 P0 bypasses found by the independent review.
//! Every case here returned Allow before the hardening fixes.

use hkit_core::{evaluate_pre_tool_use, Decision, PreToolInput};

const ROOT: &str = "/Users/u/fakebronze";

fn bash(cmd: &str, protected: &[&str]) -> PreToolInput {
    PreToolInput {
        tool_name: "Bash".into(),
        command: Some(cmd.into()),
        target_path: None,
        target_paths: Vec::new(),
        protected_paths: protected.iter().map(|p| (*p).to_string()).collect(),
        host: None,
    }
}

fn file(tool: &str, path: &str, extra: &[&str]) -> PreToolInput {
    PreToolInput {
        tool_name: tool.into(),
        command: None,
        target_path: Some(path.into()),
        target_paths: extra.iter().map(|p| (*p).to_string()).collect(),
        protected_paths: vec![ROOT.into()],
        host: None,
    }
}

fn denied(input: &PreToolInput) -> bool {
    let d = evaluate_pre_tool_use(input);
    d.decision == Decision::Deny && d.rule_id == "HG-BRONZE-READONLY"
}

#[test]
fn home_dotdot_spellings_cannot_pop_the_home_component() {
    for cmd in [
        "rm -rf ~/../u/fakebronze/x",
        "rm -rf $HOME/../u/fakebronze/x",
        "rm -rf ${HOME}/../u/fakebronze/x",
        "rm -rf ~/../u/fake*/x",
    ] {
        assert!(denied(&bash(cmd, &[ROOT])), "{cmd}");
    }
}

#[test]
fn uncollapsed_target_paths_are_checked() {
    for path in [
        "/Users/u/fakebronze/./x",
        "/Users/u/fakebronze//x",
        "/Users/u/other/../fakebronze/x",
    ] {
        assert!(denied(&file("write_file", path, &[])), "{path}");
    }
}

#[test]
fn nested_shells_and_command_substitution_are_checked() {
    for cmd in [
        "sh -c \"rm -rf /Users/u/fakebronze/x\"",
        "bash -c \"rm -rf /Users/u/fakebronze/x\"",
        "bash -c \"rm -rf /Users/u/fake*/x\"",
        "echo \"$(rm -rf /Users/u/fakebronze/x)\"",
        "bash -c \"cd /Users/u && rm -rf fakebronze\"",
    ] {
        let d = evaluate_pre_tool_use(&bash(cmd, &[ROOT]));
        assert!(denied(&bash(cmd, &[ROOT])), "{cmd}: {d:?}");
    }
}

#[test]
fn multi_file_patch_checks_every_path() {
    let input = PreToolInput {
        tool_name: "apply_patch".into(),
        command: None,
        target_path: Some("/tmp/ok.txt".into()),
        target_paths: vec!["/tmp/ok.txt".into(), format!("{ROOT}/x")],
        protected_paths: vec![ROOT.into()],
        host: None,
    };
    assert!(denied(&input));
}

// SPEC-H40:AC-2 — redirect-stripped sqlite args still reject newline/`;` dot commands.
#[test]
fn sqlite3_multiline_dot_command_is_denied() {
    let cmd = format!("sqlite3 -readonly {ROOT}/db \"select 1;\n.shell rm -rf {ROOT}\"");
    assert!(denied(&bash(&cmd, &[ROOT])), "{cmd}");
}

#[test]
fn cd_and_pushd_flag_forms_cannot_hide_the_target() {
    for cmd in [
        "cd -LP /Users/u && rm -rf fakebronze",
        "cd -e /Users/u && rm -rf fakebronze",
        "cd -@ /Users/u && rm -rf fakebronze",
        "pushd -n /Users/u && rm -rf fakebronze",
        "cd -- /Users/u && rm -rf fakebronze",
    ] {
        assert!(denied(&bash(cmd, &[ROOT])), "{cmd}");
    }
}

#[test]
fn git_in_an_ancestor_of_bronze_cannot_write() {
    for cmd in [
        "git -C /Users/u add fakebronze/x",
        "git -C /Users/u/fakebronze/.. add fakebronze/x",
        "git -C ~ add Projetos/alti/x",
    ] {
        assert!(denied(&bash(cmd, &[ROOT])), "{cmd}");
    }
}

#[test]
fn wildcard_only_windows_and_reads_stay_allowed() {
    for cmd in [
        "rm -rf build/*",
        "cat /Users/u/fakebronze/x",
        "grep -r needle /Users/u/fakebronze",
    ] {
        let d = evaluate_pre_tool_use(&bash(cmd, &[ROOT]));
        assert!(!denied(&bash(cmd, &[ROOT])), "{cmd}: {d:?}");
    }
}

// --------------------------------------------------------------------------- r2 regressions

#[test]
fn r2_home_dotdot_survives_for_redirects_and_file_tools() {
    assert!(denied(&bash("echo hi > ~/../u/fakebronze/x", &[ROOT])));
    assert!(denied(&bash("echo hi > $HOME/../u/fakebronze/x", &[ROOT])));
    for path in ["~/../u/fakebronze/x", "$HOME/../u/fakebronze/x"] {
        assert!(denied(&file("write_file", path, &[])), "{path}");
    }
    let patch = PreToolInput {
        tool_name: "apply_patch".into(),
        command: None,
        target_path: Some("/tmp/ok.txt".into()),
        target_paths: vec!["/tmp/ok.txt".into(), "~/../u/fakebronze/x".into()],
        protected_paths: vec![ROOT.into()],
        host: None,
    };
    assert!(denied(&patch));
}

#[test]
fn r2_env_split_string_cannot_hide_a_nested_script() {
    for cmd in [
        "env -S \"cd /Users/u && rm -rf fakebronze\"",
        "env -S \"bash -c 'cd /Users/u && rm -rf fakebronze'\"",
        "env --split-string \"rm -rf /Users/u/fakebronze/x\"",
    ] {
        assert!(denied(&bash(cmd, &[ROOT])), "{cmd}");
    }
}

#[test]
fn r3_env_options_and_attached_split_strings_are_scanned() {
    for cmd in [
        "env -i sh -c \"cd /Users/u && rm -rf fakebronze\"",
        "env --ignore-environment sh -c \"rm -rf /Users/u/fakebronze/x\"",
        "env -u HOME sh -c \"rm -rf /Users/u/fakebronze/x\"",
        "env -S\"cd /Users/u && rm -rf fakebronze\"",
        "env --split-string=\"rm -rf /Users/u/fakebronze/x\"",
    ] {
        assert!(denied(&bash(cmd, &[ROOT])), "{cmd}");
    }
    // A plain read through env stays allowed (the head is `cat`, not `-i`).
    assert!(!denied(&bash("env -i cat /Users/u/fakebronze/x", &[ROOT])));
}

#[test]
fn r4_eval_and_combined_short_flags_are_scanned() {
    for cmd in [
        "eval \"cd /Users/u && rm -rf fakebronze\"",
        "sh -ec \"cd /Users/u && rm -rf fakebronze\"",
        "bash -lc \"rm -rf /Users/u/fakebronze/x\"",
        "bash -xc \"rm -rf /Users/u/fakebronze/x\"",
        "zsh -ic \"rm -rf /Users/u/fakebronze/x\"",
        "node -e \"require('fs').rmSync('/Users/u/fakebronze/x')\"",
    ] {
        assert!(denied(&bash(cmd, &[ROOT])), "{cmd}");
    }
    assert!(!denied(&bash("sh -ec \"echo ok\"", &[ROOT])));
}

#[test]
fn r5_shell_errexit_does_not_swallow_the_script() {
    for cmd in [
        "sh -e -c \"cd /Users/u && rm -rf fakebronze\"",
        "bash -le -c \"rm -rf /Users/u/fakebronze/x\"",
        "bash -xe -c \"rm -rf /Users/u/fakebronze/x\"",
        "zsh -e -c \"rm -rf /Users/u/fakebronze/x\"",
        "eval -- \"cd /Users/u && rm -rf fakebronze\"",
        "eval \"cd /Users/u\" \"&& rm -rf fakebronze\"",
    ] {
        assert!(denied(&bash(cmd, &[ROOT])), "{cmd}");
    }
    assert!(!denied(&bash("sh -e -c \"echo ok\"", &[ROOT])));
}

#[test]
fn r2_builtin_and_command_wrappers_resolve_the_real_head() {
    for cmd in [
        "builtin cd && rm -rf fakebronze/x",
        "command -p cd && rm -rf fakebronze/x",
        "command -v cd && rm -rf fakebronze/x",
    ] {
        assert!(denied(&bash(cmd, &[ROOT])), "{cmd}");
    }
}

#[test]
fn r2_brace_groups_are_expanded_before_matching() {
    let cmd = "rm -rf /Users/u/sub/{a/b,c}/../../fakebronze/x";
    assert!(denied(&bash(cmd, &[ROOT])), "{cmd}");
}

#[test]
fn r2_git_add_naming_bronze_is_denied_without_dash_c() {
    assert!(denied(&bash("git add /Users/u/fakebronze/x", &[ROOT])));
    assert!(denied(&bash("git add ~/../u/fakebronze/x", &[ROOT])));
    // A commit message may mention Bronze; commit itself stays allowed.
    assert!(!denied(&bash("git commit -m x", &[ROOT])));
}
