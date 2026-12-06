//! SPEC-H09 T02: Bronze read-only additions and interpreter hint.

use crate::hooks::evaluate_pre_tool_use;
use crate::{Decision, PreToolInput};

fn bash(cmd: &str) -> PreToolInput {
    PreToolInput {
        tool_name: "Bash".into(),
        command: Some(cmd.into()),
        target_path: None,
        target_paths: Vec::new(),
        protected_paths: vec!["data/".into()],
        host: None,
    }
}

#[test]
fn read_only_heads_may_name_protected_paths() {
    // SPEC-H09:AC-1
    for cmd in [
        "cut -d, -f1 data/billing/invoices.csv",
        "tr ',' ';' < data/a.csv",
        "paste data/a.csv data/b.csv",
        "nl data/a.csv",
        "od -c data/a.csv",
        "column -t data/a.csv",
        "comm data/a.csv data/b.csv",
        "cmp data/a.csv data/b.csv",
        "diff data/a.csv data/b.csv",
        "jq . data/x.json",
        "md5 data/a.csv",
        "md5sum data/a.csv",
        "shasum -a 256 data/a.csv",
        "sha256sum data/a.csv",
    ] {
        assert_eq!(
            evaluate_pre_tool_use(&bash(cmd)).decision,
            Decision::Allow,
            "expected allow: {cmd}"
        );
    }
}

#[test]
fn alti_pipeline_is_allowed() {
    // SPEC-H09:AC-1
    let cmd = "head -3 data/billing/invoices.csv; cut -d, -f1-20 data/billing/invoices.csv | awk -F, '{print $5}' | sort | uniq -c";
    assert_eq!(evaluate_pre_tool_use(&bash(cmd)).decision, Decision::Allow);
}

#[test]
fn mutating_commands_still_denied() {
    // SPEC-H09:AC-1
    for cmd in [
        "uniq data/a.csv data/b.csv",
        "awk '{print}' data/a.csv",
        "xxd data/a.csv",
        "cut -f1 data/a.csv > data/b.csv",
        "rm data/a.csv",
    ] {
        let outcome = evaluate_pre_tool_use(&bash(cmd));
        assert_eq!(outcome.decision, Decision::Deny, "expected deny: {cmd}");
        assert_eq!(outcome.rule_id, "HG-BRONZE-READONLY", "rule for: {cmd}");
    }
}

#[test]
fn inline_interpreters_stay_denied_with_hint() {
    // SPEC-H09:AC-2
    for cmd in [
        "python3 -c \"open('data/a.csv').read()\"",
        "uv run python -c \"open('data/a.csv').read()\"",
    ] {
        let outcome = evaluate_pre_tool_use(&bash(cmd));
        assert_eq!(outcome.decision, Decision::Deny, "expected deny: {cmd}");
        assert_eq!(outcome.rule_id, "HG-BRONZE-READONLY", "rule for: {cmd}");
        let hint = outcome.remediation.as_deref().unwrap_or("");
        assert!(hint.contains("Read tool"), "hint: {hint}");
        assert!(hint.contains("cat <path> | python3 -c"), "hint: {hint}");
        assert!(
            hint.contains("script outside the protected path"),
            "hint: {hint}"
        );
    }
}

#[test]
fn piped_read_into_interpreter_is_allowed() {
    // SPEC-H09:AC-2
    let cmd = "cat data/a.csv | python3 -c \"import sys; print(sys.stdin.read())\"";
    assert_eq!(evaluate_pre_tool_use(&bash(cmd)).decision, Decision::Allow);
}

const B: &str = "/Users/shibuka/Projetos/alti";

fn deny_check(cmd: &str) {
    let outcome = evaluate_pre_tool_use(&bash(cmd));
    assert_eq!(outcome.decision, Decision::Deny, "expected deny: {cmd}");
    assert_eq!(outcome.rule_id, "HG-BRONZE-READONLY", "rule for: {cmd}");
}

fn allow_check(cmd: &str) {
    let outcome = evaluate_pre_tool_use(&bash(cmd));
    assert_eq!(
        outcome.decision,
        Decision::Allow,
        "expected allow: {cmd} ({}: {})",
        outcome.rule_id,
        outcome.reason
    );
}

#[test]
fn h10_shell_lexing_cases_denied() {
    // SPEC-H10:AC-1
    for cmd in [
        format!("cat /tmp/a & rm -rf {B}/x"),
        format!("cat /tmp/a>{B}/x"),
        "rm $'opencode.db'".to_string(),
        format!(">/tmp/cat rm -rf {B}/x"),
        format!("echo ok # '\nrm -rf {B}/x # '"),
    ] {
        deny_check(&cmd);
    }
}

#[test]
fn h10_redirects_denied() {
    // SPEC-H10:AC-1
    for cmd in [
        format!("cat {B}/a 1>{B}/x"),
        format!("2> {B}/x"),
        format!("&>{B}/x"),
        format!("0<>{B}/b"),
        format!("{{fd}}>{B}/x"),
        format!("cat /tmp/a >| {B}/cat"),
        format!("git status > {B}/x"),
    ] {
        deny_check(&cmd);
    }
}

#[test]
fn h10_attached_paths_denied() {
    // SPEC-H10:AC-1
    for cmd in [
        format!("cp /tmp/a --target-directory={B}"),
        format!("dd of={B}/x"),
        format!("sort -o{B}/x"),
        format!("tar -cf{B}/x.tar /tmp/a"),
    ] {
        deny_check(&cmd);
    }
}

#[test]
fn h10_program_text_detected_and_awk_denied() {
    // SPEC-H10:AC-1
    for cmd in [
        format!("awk '{{print > \"{B}/x\"}}'"),
        "awk '{print > \"opencode.db\"}' /tmp/a".to_string(),
    ] {
        deny_check(&cmd);
    }
    let protected = crate::bronze::collect_protected_paths(&["data/".into()]);
    for cmd in [
        format!("sed -n 'w {B}/x' /tmp/a"),
        "sed -n 'wdata/x' /tmp/a".to_string(),
        "sed -n '-e1p;wdata/x' /tmp/a".to_string(),
        "sed --expression=wdata/x /tmp/a".to_string(),
        "sed -n '1p;w/Users/shibuka/foo/../../../../Users/shibuka/Projetos/alti/x' /tmp/in"
            .to_string(),
    ] {
        let tokens = crate::tokenize_shell(&cmd);
        assert!(
            crate::bronze::names_protected("sed", &cmd, &tokens, &protected),
            "mention missed: {cmd}"
        );
    }
}

#[test]
fn h10_wrappers_and_shells_denied() {
    // SPEC-H10:AC-1
    for cmd in [
        format!("env -S \"rm {B}/a\""),
        "/usr/bin/env -S \"rm opencode.db\"".to_string(),
        format!("env -i bash -c \"rm {B}/a\""),
        "nice sh -c \"rm -rf data\"".to_string(),
    ] {
        deny_check(&cmd);
    }
}

#[test]
fn h10_false_denial_guards_allowed() {
    // SPEC-H10:AC-1
    for cmd in [
        "grep '>' data/billing/invoices.csv",
        "grep \\> data/a.csv",
        "cat data/a.csv 2>&1",
        "cat data/a.csv > /tmp/out.csv",
        "cut -d, -f1-20 data/billing/invoices.csv",
        "head -3 data/a.csv",
        "find data -name '*.csv'",
        "file -b data/a.csv",
        "cat /tmp/a",
        "rm /tmp/a",
    ] {
        allow_check(cmd);
    }
}

#[test]
fn h10_interpreter_heads_denied() {
    // SPEC-H10:AC-3
    for cmd in [
        format!("eval \"rm {B}/a\""),
        format!("dash -c \"rm {B}/a\""),
        format!("ksh -c \"rm {B}/a\""),
        "source data/x.sh".to_string(),
        "python3 -c \"open('data/a').read()\"".to_string(),
    ] {
        let outcome = evaluate_pre_tool_use(&bash(&cmd));
        assert_eq!(outcome.decision, Decision::Deny, "expected deny: {cmd}");
        assert_eq!(outcome.rule_id, "HG-BRONZE-READONLY", "rule for: {cmd}");
        let hint = outcome.remediation.as_deref().unwrap_or("");
        assert!(hint.contains("Read tool"), "hint for {cmd}: {hint}");
        assert!(
            hint.contains("cat <path> | python3 -c"),
            "hint for {cmd}: {hint}"
        );
    }
}

#[test]
fn h10_git_without_cases_denied() {
    // SPEC-H10:AC-4
    for cmd in [
        format!("git diff --output={B}/x"),
        format!("git archive -o {B}/x.tar HEAD"),
        format!("git format-patch -o {B} HEAD~1"),
        format!("git init {B}/new"),
        format!("git clone /tmp/r {B}/new"),
        "git checkout -- data/x".to_string(),
        "git restore data/x".to_string(),
        "git rm data/x".to_string(),
        "git clean -fd data/".to_string(),
        "git grep -O'rm -f' x -- data/".to_string(),
        format!("git -c 'diff.external=rm -rf {B}/x' diff"),
        format!("GIT_EXTERNAL_DIFF='rm -rf {B}/x' git diff"),
        format!("git -c 'core.fsmonitor=rm -rf {B}/x' status"),
        format!("git --git-dir {B}/.git --work-tree {B} add x"),
        "git -C r --attr-source status checkout -- data/f".to_string(),
        format!("git -C {B} worktree add --detach rel_wt"),
        "git -C /Users/shibuka/foo/../Projetos/alti add x".to_string(),
        "git grep -nOcat x -- data/".to_string(),
    ] {
        deny_check(&cmd);
    }
}

#[test]
fn h10_git_reads_allowed() {
    // SPEC-H10:AC-4
    for cmd in [
        "git log -- data/billing/invoices.csv",
        "git diff data/",
        "git show HEAD:data/x.csv",
        "git grep -o invoice -- data/",
        "git -C /Users/shibuka/Projetos/alti status",
        "git -C /Users/shibuka/Projetos/alti log --oneline",
        "git -C /Users/shibuka/Projetos/alti worktree list",
        "git clone --shared /Users/shibuka/Projetos/alti /tmp/c",
        "git clone -s -q /Users/shibuka/orca/workspaces/alti/grouper /tmp/c",
        "git add data/x && hkit verify && git commit -m \"data/x\"",
        "git commit -m \"fix data/x loader\"",
    ] {
        allow_check(cmd);
    }
}

#[test]
fn h10_git_denied_forms() {
    // SPEC-H10:AC-4
    for cmd in [
        "git grep --op=cat x -- data/",
        "git grep --open-files-in-page=cat x -- data/",
        "git diff --ext-d data/",
        "git -C /Users/shibuka/Projetos/alti worktree add --detach rel_wt",
        "git -C /Users/shibuka/Projetos/alti worktree add /tmp/wt",
        "git -C /Users/shibuka/Projetos/alti worktree add --detach /tmp/wt",
        "git clone /Users/shibuka/Projetos/alti /tmp/c",
        "git clone --shared /Users/shibuka/Projetos/alti /Users/shibuka/Projetos/alti/sub",
        "git clone --shared /Users/shibuka/Projetos/alti /Users/shibuka",
        "git clone --shared -c x=y /Users/shibuka/Projetos/alti /tmp/c",
        "git clone --shared --separate-git-dir /Users/shibuka/Projetos/alti/.git /Users/shibuka/Projetos/alti /tmp/c",
        "git clone --shared --reference /tmp/r /Users/shibuka/Projetos/alti /tmp/c",
        "git clone --shared /Users/shibuka/Projetos/alti rel_dst",
        "git push /Users/shibuka/Projetos/alti HEAD",
        "git -C /Users/shibuka/foo/../Projetos/alti add x",
        "git -C /Users/shibuka/Projetos/alti commit -m x",
        "git -C /Users/shibuka/Projetos/alti -C sub log",
        "GIT_EDITOR=vi git commit -m \"data/x\"",
    ] {
        deny_check(cmd);
    }
}

#[test]
fn h10_collapse_examples() {
    // SPEC-H10:AC-1
    use crate::bronze_lex::collapse;
    for (input, want) in [
        (
            "/Users/shibuka/foo/../Projetos/alti/x",
            "/Users/shibuka/Projetos/alti/x",
        ),
        ("../x", "../x"),
        ("a//b/./c/../d", "a/b/d"),
        ("/a/../../b", "/b"),
    ] {
        assert_eq!(collapse(input), want, "collapse: {input}");
    }
}

#[test]
fn h10_token_suffixes_examples() {
    // SPEC-H10:AC-1
    use crate::bronze_lex::token_suffixes;
    assert_eq!(token_suffixes("a/b"), ["a/b", "/b", "b"]);
    assert_eq!(
        token_suffixes("-e1p;wdata/x"),
        ["-e1p;wdata/x", "wdata/x", "/x", "x"]
    );
}

#[test]
fn h10_double_quote_substitution_denied() {
    // SPEC-H10:AC-1
    for cmd in [
        format!("cat \"$(rm -rf {B}/x)\""),
        format!("cat \"`rm -rf {B}/x`\""),
    ] {
        deny_check(&cmd);
    }
    for cmd in ["grep '$' data/a.csv", "grep \"\\$x\" data/a.csv"] {
        allow_check(cmd);
    }
}

#[test]
fn h10_partly_quoted_redirect_denied() {
    // SPEC-H10:AC-1
    for cmd in [
        format!("cat {B}/a \">\">{B}/x"),
        format!("cat {B}/a '>'{B}/x"),
    ] {
        deny_check(&cmd);
    }
    for cmd in [
        "grep '>' data/a.csv",
        "cat data/a.csv 2>&1",
        "cat data/a.csv > /tmp/out.csv",
    ] {
        allow_check(cmd);
    }
}

#[test]
fn h10_token_suffixes_include_slash_start() {
    // SPEC-H10:AC-1
    use crate::bronze_lex::token_suffixes;
    let suffixes = token_suffixes("1p;w/a/b");
    assert!(suffixes.contains(&"/a/b"), "suffixes: {suffixes:?}");
    assert!(suffixes.contains(&"a/b"), "suffixes: {suffixes:?}");
}

#[test]
fn h10_no_command_head_fails_closed() {
    // SPEC-H10:AC-1
    let tokens = vec!["FOO=data/".to_string()];
    let protected = crate::bronze::collect_protected_paths(&["data/".into()]);
    let outcome = crate::bronze::check_protected_shell_mutation(
        "FOO=data/",
        "FOO=data/",
        &tokens,
        &protected,
    );
    assert!(
        outcome
            .as_ref()
            .is_some_and(|d| d.decision == Decision::Deny && d.rule_id == "HG-BRONZE-READONLY"),
        "outcome: {outcome:?}"
    );
}

#[test]
fn h10_sed_mention_requires_w_prefix() {
    // SPEC-H10:AC-1
    let protected = crate::bronze::collect_protected_paths(&["data/".into()]);
    for cmd in [
        "sed -n 'wdata/x' /tmp/a",
        "sed -n '-e1p;wdata/x' /tmp/a",
        "sed --expression=wdata/x /tmp/a",
    ] {
        let tokens = crate::tokenize_shell(cmd);
        assert!(
            crate::bronze::names_protected("sed", cmd, &tokens, &protected),
            "mention missed: {cmd}"
        );
    }
    allow_check("sed -i s/a/b/ tests/test_data_loader.py");
    deny_check("sed -i s/a/b/ data/x");
}

#[test]
fn h10_t02_section2_listed_reads_denied() {
    // SPEC-H10:AC-1
    for cmd in [
        format!("find {B} -fprint {B}/x"),
        format!("sqlite3 -readonly {B}/db \".output {B}/x\""),
        format!("rg --pre {B}/evil x /tmp/f"),
        format!("rg --hostname-bin {B}/evil x /tmp/f"),
        format!("file -bC {B}/x"),
        format!("sort {B}/in -o {B}/out"),
        format!("sed -n 'w {B}/x'"),
        "sed -n 'wdata/x' /tmp/a".to_string(),
        "sed -n '-e1p;wdata/x' /tmp/a".to_string(),
        "sed --expression=wdata/x /tmp/a".to_string(),
    ] {
        deny_check(&cmd);
    }
}

#[test]
fn h10_t02_read_list_allowed() {
    // SPEC-H10:AC-2
    for cmd in [
        "grep -rn invoice data/".to_string(),
        "find data -name '*.csv'".to_string(),
        "file -b data/a.csv".to_string(),
        "file --mime-type data/a.csv".to_string(),
        "du -sh data".to_string(),
        "sed -n 1,5p data/a.csv".to_string(),
        "sed -n '/invoice/p' data/a.csv".to_string(),
        "sed 5q data/a.csv".to_string(),
        "sort -t, -k2 data/a.csv".to_string(),
        "sort -nr data/a.csv".to_string(),
        "sort -k2,2 -t, data/a.csv".to_string(),
        "sort data/a.csv".to_string(),
        "uniq -c data/a.csv".to_string(),
        "uniq -f 1 data/a.csv".to_string(),
        format!("sqlite3 -readonly {B}/db .tables"),
        format!("sqlite3 -readonly {B}/db .schema"),
        format!("sqlite3 -readonly -header -csv {B}/db \"SELECT edited_at FROM t\""),
        "echo data/a.csv".to_string(),
    ] {
        allow_check(&cmd);
    }
}

#[test]
fn h10_t02_read_list_denied() {
    // SPEC-H10:AC-2
    for cmd in [
        "awk '{print}' data/a.csv".to_string(),
        "rg x data/".to_string(),
        "xxd data/a.csv".to_string(),
        "tree data".to_string(),
        "tar -tf data/x.tar".to_string(),
        "sort -o data/b data/a".to_string(),
        "sort -uo data/b data/a".to_string(),
        "sort --output=data/b data/a".to_string(),
        "sort -T data data/a".to_string(),
        "sort --compress-program=gzip data/a".to_string(),
        "sort data/a -k".to_string(),
        "uniq data/a data/b".to_string(),
        "uniq - data/b".to_string(),
        "uniq -- data/a data/b".to_string(),
        "sed s/a/b/ data/a.csv".to_string(),
        "sed -i 1p data/a.csv".to_string(),
        "sed -n data/a.csv".to_string(),
        "sed -f prog data/a.csv".to_string(),
        "find data -delete".to_string(),
        "find data -name x -exec rm {} ;".to_string(),
        "file -C -m data/m".to_string(),
        "file --compile data/m".to_string(),
        format!("sqlite3 {B}/db .tables"),
        format!("sqlite3 -readonly {B}/db \".output /tmp/x\""),
        format!("sqlite3 -readonly {B}/db \"SELECT writefile('/tmp/x','y')\""),
        format!("sqlite3 -readonly {B}/db \"SELECT 1-writefile('x','y')\""),
        format!("sqlite3 -readonly {B}/db \"ATTACH 'x' AS y\""),
        format!("sqlite3 -readonly {B}/db"),
        format!("sqlite3 -readonly -separator {B}/db"),
    ] {
        deny_check(&cmd);
    }
    let outcome = evaluate_pre_tool_use(&bash("rg x data/"));
    assert_eq!(
        outcome.remediation.as_deref(),
        Some("Read it with a read-list command and pipe the output: `cat <path> | <cmd>`; search directories with `grep -r`.")
    );
}

#[test]
fn h11_text_flag_values_are_not_mentions_allowed() {
    // SPEC-H11:AC-2
    for cmd in [
        "pytest -k data",
        "pytest -kdata",
        "uv run pytest -q tests/test_x.py -k data",
        "python -m pytest -m data",
        "python3 -m pytest -k 'data and not slow'",
        "cargo test --features=data",
        "cargo test -F data",
        "gh pr create --title x --body 'fix data loader'",
        "gh pr create -t x -b 'about data'",
        "gh issue create --body=data",
        "vitest run -t data",
        "npx vitest -t data",
        "./node_modules/.bin/vitest run --testNamePattern data",
    ] {
        allow_check(cmd);
    }
}

#[test]
fn h11_text_flag_values_are_not_mentions_denied() {
    // SPEC-H11:AC-2
    for cmd in [
        "rm -rf data".to_string(),
        "pytest data".to_string(),
        "pytest -k -- data".to_string(),
        "pytest -k data data/x.py".to_string(),
        "pytest -k >/Users/shibuka/Projetos/alti/x foo".to_string(),
        "cargo test -F 2>data/x".to_string(),
        "gh repo clone o/r -u -b /Users/shibuka/Projetos/alti/x".to_string(),
        "gh pr create -t -b data/x".to_string(),
        "gh pr create --body \"$(rm -rf data)\"".to_string(),
        "uv run python -c \"open('data/x','w')\"".to_string(),
        "uv run -k data".to_string(),
        "pytest -k data > data/x".to_string(),
    ] {
        deny_check(&cmd);
    }
}

#[test]
fn h18_ac1_read_only_git_forms() {
    // SPEC-H18:AC-1
    let repo = "/Users/shibuka/Projetos/alti";
    for form in [
        "worktree list 2>&1",
        "worktree list 2>/dev/null",
        "worktree list --porcelain > /tmp/x",
        "worktree list 2> /dev/null",
        "branch",
        "branch --list",
        "branch -a",
        "branch -r -v",
        "branch --show-current",
        "branch --list 'spec-*'",
        "remote",
        "remote -v",
        "remote get-url origin",
        "config --get remote.origin.url",
        "config --get-all x",
        "config --list",
        "config --get --type=bool core.bare",
        "count-objects -v",
    ] {
        allow_check(&format!("git -C {repo} {form}"));
    }
    let mut denied: Vec<String> = [
        "branch foo",
        "branch -D foo",
        "branch -m a b",
        "branch -c a b",
        "branch -a foo",
        "branch --set-upstream-to=x",
        "branch --edit-description",
        "remote add x y",
        "remote remove x",
        "remote set-url x y",
        "remote prune x",
        "config user.name x",
        "config --unset x",
        "config --unse x",
        "config --get x --add y",
        "config --list --file=/tmp/x",
        "config --list -zf /tmp/x",
        "config --get x -f/tmp/y",
        "fetch",
        "gc",
    ]
    .iter()
    .map(|form| format!("git -C {repo} {form}"))
    .collect();
    denied.push(format!("git -C {repo} worktree list > {repo}/x"));
    for cmd in denied {
        deny_check(&cmd);
    }
}

#[test]
fn expansion_only_segments_carry_no_subcommand() {
    // Parameter expansions (`$HOME`, `${HOME}`, `"$HOME"`) cannot run a
    // sub-command, so read-only heads may use them; `$(…)`, backticks,
    // grouping, unquoted `&` and stray redirects still make a segment unsafe.
    use super::segment_expansion_only;
    use crate::bronze_lex::lex_segment;
    let ok = [
        "echo $HOME",
        "echo \"$HOME\"",
        "echo ${HOME}",
        "echo $HOME/.cht",
        "HOME=$HOME/.cht chrome --headless",
        "echo x > /tmp/f",
        "ls $HOME 2>&1",
    ];
    for seg in ok {
        let lexed = lex_segment(seg);
        assert!(segment_expansion_only(&lexed), "seg={seg}");
    }
    let bad = [
        "echo $(rm -rf $HOME)",
        "echo `rm -rf $HOME`",
        "echo ${HOME:?$(rm x)}",
        "(rm -rf $HOME)",
        "echo $HOME & rm -rf $HOME",
        "echo a>b",
    ];
    for seg in bad {
        assert!(
            !segment_expansion_only(&lex_segment(seg)),
            "seg={seg} must not be expansion-only"
        );
    }
}
