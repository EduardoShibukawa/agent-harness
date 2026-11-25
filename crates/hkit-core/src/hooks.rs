//! PreToolUse shell/guard policies, fail-closed Stop gate, and circuit breaker.

use crate::verify::detect_cli_secret_exposure;
use crate::{
    Decision, EvidenceReceipt, HookDecision, HookState, PreToolInput, DEFAULT_PROTECTED_PATHS,
};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;

/// Append-only hook event for observability.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HookEvent {
    pub timestamp_utc: String,
    pub phase: String,
    pub tool_name: Option<String>,
    pub target_path: Option<String>,
    pub decision: Decision,
    pub rule_id: String,
    pub reason: String,
    pub remediation: Option<String>,
    pub host: String,
    pub repo_root: String,
    pub payload_preview: Option<String>,
    pub trace_id: Option<String>,
    /// Metadata of an append-only PostToolUse hint (`id`, `kind`, `paths`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<serde_json::Value>,
}

/// Append a hook event to the append-only JSONL log.
pub fn append_hook_event(repo_root: &Path, event: &HookEvent) {
    let events_dir = repo_root.join(".storage/harness");
    let _ = fs::create_dir_all(&events_dir);
    let events_path = events_dir.join("hook_events.jsonl");
    if let Ok(line) = serde_json::to_string(event) {
        let _ = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&events_path)
            .and_then(|mut f| std::io::Write::write_all(&mut f, format!("{line}\n").as_bytes()));
    }
}

/// Interpreter/runner command heads that can execute arbitrary inline code and
/// must never be allowed to touch a protected Bronze path via an inline script.
const INLINE_INTERPRETERS: &[&str] = &[
    "python", "python3", "node", "bash", "sh", "zsh", "ruby", "perl", "uv", "deno", "bun", "pwsh",
];

/// Evaluate PreToolUse policies for shell parser safety, Bronze RO protection,
/// CLI secret exposure, and blocked sleep polling loops.
pub fn evaluate_pre_tool_use(input: &PreToolInput) -> HookDecision {
    let protected = collect_protected_paths(&input.protected_paths);
    if let Some(target) = input.target_path.as_deref() {
        if !crate::loop_guard::is_read_only_tool(&input.tool_name)
            && path_hits_protected(target, &protected)
        {
            return HookDecision::deny(
                "HG-BRONZE-READONLY",
                format!(
                    "blocked mutating tool '{}' on protected Bronze path '{target}'",
                    input.tool_name
                ),
                "External Bronze sources are strictly READ-ONLY; use a detached worktree outside Bronze.",
            );
        }
    }
    let Some(cmd) = input.command.as_deref() else {
        return HookDecision::allow("HG-PRE-OK", "no shell command to inspect");
    };
    if let Some(reason) = detect_cli_secret_exposure(cmd) {
        return HookDecision::deny(
            "HG-SECRET-ARGV",
            reason,
            "Pass secrets via stdin, file descriptor, or secret manager rather than CLI argv literals.",
        );
    }
    let segments = split_shell_segments(cmd);
    if is_sleep_polling_loop(&segments) {
        return HookDecision::deny(
            "HG-NO-SLEEP-POLL",
            "blocked sleep polling loop in shell command",
            "Use event-driven orchestration/monitor or deterministic CLI checks instead of sleep polling loops",
        );
    }
    for seg in &segments {
        let tokens = tokenize_shell(seg);
        let Some((cmd_idx, cmd_name)) = find_command_head(&tokens) else {
            continue;
        };
        if cmd_name == "git" {
            if let Some(decision) = check_git_segment(&tokens[cmd_idx + 1..], &protected) {
                return decision;
            }
        }
        if let Some(decision) =
            check_protected_shell_mutation(cmd_name, seg, &tokens[cmd_idx..], &protected)
        {
            return decision;
        }
    }
    HookDecision::allow("HG-PRE-OK", "command satisfies PreToolUse invariants")
}

/// Canonical blake3 hash over the security-relevant EvidenceReceipt fields.
pub fn compute_canonical_receipt_hash(r: &EvidenceReceipt) -> String {
    let canonical = format!(
        "{}|{}|{}|{}|{}|{}|{}|{}|{}|{}",
        r.receipt_id,
        r.git_sha,
        r.working_tree_hash,
        r.verdict,
        r.tests_run,
        r.tests_passed,
        r.tests_failed,
        r.ratchet_status,
        r.epoch_secs,
        r.summary
    );
    format!("blake3:{}", blake3::hash(canonical.as_bytes()).to_hex())
}

/// Fail-closed Stop gate enforcing a valid, non-zero-test, tree-hash-matched,
/// unexpired, hash-tamper-free receipt.
pub fn evaluate_stop_gate(
    receipt: Option<&EvidenceReceipt>,
    current_tree_hash: &str,
    max_age_secs: u64,
    now_epoch_secs: u64,
) -> HookDecision {
    let Some(r) = receipt else {
        return HookDecision::deny(
            "HG-STOP-NO-RECEIPT",
            "no verification EvidenceReceipt found".to_string(),
            "Run `hkit verify --diff`.".to_string(),
        );
    };
    let checks = [
        (
            r.receipt_hash != compute_canonical_receipt_hash(r),
            "HG-STOP-TAMPERED-RECEIPT",
        ),
        (r.verdict != "PASS", "HG-STOP-VERDICT-FAIL"),
        (
            r.tests_run == 0 || r.tests_failed > 0 || r.tests_passed == 0,
            "HG-STOP-ZERO-TESTS",
        ),
        (
            r.working_tree_hash != current_tree_hash,
            "HG-STOP-STALE-TREE",
        ),
        (
            now_epoch_secs.saturating_sub(r.epoch_secs) > max_age_secs,
            "HG-STOP-EXPIRED-RECEIPT",
        ),
    ];
    for (bad, id) in checks {
        if bad {
            return HookDecision::deny(
                id,
                "receipt failed the stop gate".to_string(),
                "Rerun `hkit verify --diff`.".to_string(),
            );
        }
    }
    HookDecision::allow("HG-STOP-OK", "fresh content-bound PASS receipt verified")
}

/// Track consecutive identical failures and trip a 3x circuit breaker (`exit 2`),
/// resetting immediately on any clean execution (`None`).
pub fn update_circuit_breaker(
    state: &mut HookState,
    failure_signature: Option<&str>,
) -> HookDecision {
    let Some(sig) = failure_signature.map(str::trim).filter(|s| !s.is_empty()) else {
        state.consecutive_failures = 0;
        state.last_failure_signature = None;
        state.thrash_count = 0;
        return HookDecision::allow("HG-POST-RESET", "clean execution reset circuit breaker");
    };
    let norm = normalize_failure_signature(sig);
    if state.last_failure_signature.as_deref() == Some(norm.as_str()) {
        state.consecutive_failures = state.consecutive_failures.saturating_add(1);
    } else {
        state.consecutive_failures = 1;
        state.last_failure_signature = Some(norm);
    }
    if state.consecutive_failures >= 2 {
        state.thrash_count = state.thrash_count.saturating_add(1);
    }
    if state.consecutive_failures >= 3 {
        state.total_denies = state.total_denies.saturating_add(1);
        state.recent_denies = state.recent_denies.saturating_add(1);
        return HookDecision::deny(
            "HG-CIRCUIT-BREAKER-3X",
            format!(
                "circuit breaker tripped after {} consecutive identical failures",
                state.consecutive_failures
            ),
            "Stop retrying the identical failing action; inspect the error, switch strategy, or escalate.",
        );
    }
    HookDecision::allow(
        "HG-POST-RECORDED",
        format!(
            "recorded failure {}/3 before circuit breaker",
            state.consecutive_failures
        ),
    )
}

fn collect_protected_paths(extra: &[String]) -> Vec<String> {
    let mut paths: Vec<String> = DEFAULT_PROTECTED_PATHS
        .iter()
        .map(|s| (*s).to_string())
        .collect();
    for p in extra {
        if !p.is_empty() && !paths.iter().any(|existing| existing == p) {
            paths.push(p.clone());
        }
    }
    paths
}

/// Decide whether an Antigravity `Stop` hook may force the agent to continue.
pub fn should_agy_stop_continue(
    termination_reason: &str,
    continuation_active: bool,
    tree_dirty: bool,
) -> bool {
    termination_reason == "NO_TOOL_CALL" && !continuation_active && tree_dirty
}

fn path_hits_protected(candidate: &str, protected: &[String]) -> bool {
    let clean = candidate
        .trim()
        .trim_start_matches("./")
        .trim_end_matches('/');
    if clean.is_empty() {
        return false;
    }
    protected.iter().any(|prot| {
        let p = prot.trim().trim_start_matches("./").trim_end_matches('/');
        if p.is_empty() {
            return false;
        }
        if p.starts_with('/') {
            clean == p || clean.starts_with(&format!("{p}/"))
        } else {
            clean == p
                || clean.starts_with(&format!("{p}/"))
                || clean.ends_with(&format!("/{p}"))
                || clean.contains(&format!("/{p}/"))
        }
    })
}

fn segment_mentions_protected(raw_segment: &str, prot: &str) -> bool {
    let p = prot.trim().trim_start_matches("./").trim_end_matches('/');
    if p.is_empty() {
        return false;
    }
    let mut rest = raw_segment;
    while let Some(pos) = rest.find(p) {
        let before = rest[..pos].chars().last();
        let after = rest[pos + p.len()..].chars().next();
        let is_ident = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == '-';
        if p.starts_with('/')
            || (before.is_none_or(|c| !is_ident(c)) && after.is_none_or(|c| !is_ident(c)))
        {
            return true;
        }
        rest = &rest[pos + p.len()..];
    }
    false
}

pub fn split_shell_segments(cmd: &str) -> Vec<String> {
    split_shell_with(cmd, true)
}

/// Split shell command into top-level chains (`;`, `&&`, `||`, `\n`) while
/// keeping `|` pipelines intact inside each item.
pub fn split_shell_lists(cmd: &str) -> Vec<String> {
    split_shell_with(cmd, false)
}

fn split_shell_with(cmd: &str, split_pipes: bool) -> Vec<String> {
    let (mut segments, mut cur, mut chars) = (Vec::new(), String::new(), cmd.chars().peekable());
    let (mut in_single, mut in_double, mut escaped) = (false, false, false);
    while let Some(ch) = chars.next() {
        if escaped {
            cur.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' && !in_single {
            cur.push(ch);
            escaped = true;
            continue;
        }
        if ch == '\'' && !in_double {
            in_single = !in_single;
            cur.push(ch);
            continue;
        }
        if ch == '"' && !in_single {
            in_double = !in_double;
            cur.push(ch);
            continue;
        }
        if !in_single && !in_double {
            match ch {
                ';' | '\n' => {
                    push_segment(&mut segments, &mut cur);
                    continue;
                }
                '&' if chars.peek() == Some(&'&') => {
                    chars.next();
                    push_segment(&mut segments, &mut cur);
                    continue;
                }
                '|' => {
                    let is_or = chars.peek() == Some(&'|');
                    if is_or {
                        chars.next();
                        push_segment(&mut segments, &mut cur);
                        continue;
                    }
                    if split_pipes {
                        push_segment(&mut segments, &mut cur);
                        continue;
                    }
                }
                _ => {}
            }
        }
        cur.push(ch);
    }
    push_segment(&mut segments, &mut cur);
    segments
}

fn push_segment(segments: &mut Vec<String>, cur: &mut String) {
    let trimmed = cur
        .trim()
        .trim_start_matches('(')
        .trim_end_matches(')')
        .trim();
    if !trimmed.is_empty() {
        segments.push(trimmed.to_string());
    }
    cur.clear();
}

pub fn tokenize_shell(seg: &str) -> Vec<String> {
    let (mut tokens, mut cur) = (Vec::new(), String::new());
    let (mut in_single, mut in_double, mut escaped, mut had_token) = (false, false, false, false);
    for ch in seg.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
            had_token = true;
            continue;
        }
        if ch == '\\' && !in_single {
            escaped = true;
            had_token = true;
            continue;
        }
        if ch == '\'' && !in_double {
            in_single = !in_single;
            had_token = true;
            continue;
        }
        if ch == '"' && !in_single {
            in_double = !in_double;
            had_token = true;
            continue;
        }
        if !in_single && !in_double && ch.is_whitespace() {
            if had_token || !cur.is_empty() {
                tokens.push(std::mem::take(&mut cur));
                had_token = false;
            }
            continue;
        }
        cur.push(ch);
        had_token = true;
    }
    if had_token || !cur.is_empty() {
        tokens.push(cur);
    }
    tokens
}

pub fn find_command_head(tokens: &[String]) -> Option<(usize, &str)> {
    for (idx, tok) in tokens.iter().enumerate() {
        let t = tok.as_str();
        if matches!(
            t,
            "do" | "then" | "else" | "elif" | "if" | "!" | "{" | "env" | "command"
        ) {
            continue;
        }
        if is_env_assignment(t) {
            continue;
        }
        let base = t.rsplit('/').next().unwrap_or(t);
        return Some((idx, base));
    }
    None
}

fn is_env_assignment(tok: &str) -> bool {
    let Some((k, _)) = tok.split_once('=') else {
        return false;
    };
    !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn is_sleep_polling_loop(segments: &[String]) -> bool {
    let mut has_loop = false;
    let mut has_sleep = false;
    for seg in segments {
        let tokens = tokenize_shell(seg);
        if let Some(first) = tokens.first() {
            if matches!(first.as_str(), "while" | "until" | "for") {
                has_loop = true;
            }
        }
        if let Some((_, cmd_name)) = find_command_head(&tokens) {
            if cmd_name == "sleep" {
                has_sleep = true;
            }
        }
        if tokens.iter().any(|t| t == "while" || t == "until")
            && tokens.iter().any(|t| t == "sleep")
        {
            return true;
        }
    }
    has_loop && has_sleep
}

#[rustfmt::skip]
const GIT_2ARG_OPTS: &[&str] = &["--git-dir", "--work-tree", "--namespace", "--super-prefix", "--exec-path", "--config-env"];

#[rustfmt::skip]
fn hookspath(v: &str) -> bool { v.split('=').next().unwrap_or(v).trim().eq_ignore_ascii_case("core.hookspath") }

/// Walk git global options: `(repo_dir, hookspath_override, subcmd_idx)`.
fn scan_git_globals(a: &[String]) -> (Option<String>, bool, Option<usize>) {
    let (mut dir, mut hp, mut i) = (None, false, 0);
    while i < a.len() {
        let s = a[i].as_str();
        let val = |p: &str| {
            s.strip_prefix(p)
                .filter(|v| !v.is_empty())
                .map(str::to_string)
        };
        if s == "-C" {
            dir = a.get(i + 1).cloned();
            i += 2;
        } else if let Some(v) = val("-C")
            .or_else(|| val("--git-dir="))
            .or_else(|| val("--work-tree="))
        {
            dir = Some(v);
            i += 1;
        } else if s == "-c" {
            hp |= a.get(i + 1).is_some_and(|v| hookspath(v));
            i += 2;
        } else if let Some(v) = val("-c").or_else(|| val("--config-env=")) {
            hp |= hookspath(&v);
            i += 1;
        } else if GIT_2ARG_OPTS.contains(&s) {
            i += 2;
        } else if !s.starts_with('-') {
            return (dir, hp, Some(i));
        } else {
            i += 1;
        }
    }
    (dir, hp, None)
}

/// True when `cmd` runs a real `git commit` (not text inside `-m "git commit"`).
pub fn is_git_commit_command(cmd: &str) -> bool {
    split_shell_segments(cmd).into_iter().any(|seg| {
        let t = tokenize_shell(&seg);
        find_command_head(&t).is_some_and(|(i, n)| {
            let sub = scan_git_globals(&t[i + 1..]).2;
            n == "git" && sub.is_some_and(|j| t[i + 1 + j] == "commit")
        })
    })
}

/// True when `cmd` sends a successful `orca orchestration send --type worker_done`.
pub fn is_worker_done_success_command(cmd: &str) -> bool {
    split_shell_segments(cmd).into_iter().any(|seg| {
        let t = tokenize_shell(&seg);
        find_command_head(&t).is_some_and(|(i, n)| {
            let r = &t[i + 1..];
            let has = |s: &str| r.iter().any(|x| x == s);
            let pair = |f: &str, v: &str| {
                r.iter().enumerate().any(|(k, x)| {
                    x == &format!("{f}={v}") || (x == f && r.get(k + 1).is_some_and(|n| n == v))
                })
            };
            let orca = n == "orca" || n.ends_with("/orca");
            orca && has("orchestration")
                && has("send")
                && !pair("--outcome", "failed")
                && (r
                    .iter()
                    .any(|x| x.contains("worker_done") && x.contains("succeeded"))
                    || pair("--type", "worker_done") && pair("--outcome", "succeeded"))
        })
    })
}

fn check_git_segment(args: &[String], protected: &[String]) -> Option<HookDecision> {
    let (repo_dir, hookspath_config, subcmd_idx) = scan_git_globals(args);
    let idx = subcmd_idx?;
    let subcmd = args[idx].as_str();
    let rest = &args[idx + 1..];
    let d = |why: String| {
        Some(HookDecision::deny(
            "HG-NO-VERIFY-BYPASS",
            why,
            "Remove the bypass flag/override and pass the harness gates cleanly.".to_string(),
        ))
    };
    if hookspath_config && matches!(subcmd, "commit" | "push" | "merge") {
        return d("blocked 'git -c core.hooksPath=...' hook bypass".into());
    }
    if subcmd == "config" && rest.iter().any(|a| hookspath(a)) {
        let ro = [
            "--get",
            "--get-all",
            "--get-regexp",
            "--list",
            "-l",
            "--show-origin",
        ];
        if !rest.iter().any(|a| ro.contains(&a.as_str())) {
            return d("blocked mutating 'git config core.hooksPath'".into());
        }
    }
    if let Some(dir) = repo_dir {
        if path_hits_protected(&dir, protected) && !is_read_only_git_subcmd(subcmd, rest) {
            return Some(HookDecision::deny("HG-BRONZE-READONLY", format!("blocked mutating git subcommand '{subcmd}' on protected Bronze repo '{dir}'"), "Create a detached worktree outside Bronze (`git -C <bronze> worktree add --detach /tmp/...`).".to_string()));
        }
    }
    if matches!(subcmd, "commit" | "push" | "merge") {
        let mut skip = false;
        for arg in rest {
            if skip {
                skip = false;
                continue;
            }
            let a = arg.as_str();
            if a == "--" {
                break;
            }
            if subcmd == "commit"
                && matches!(
                    a,
                    "-m" | "-F" | "-C" | "-c" | "-t" | "-S" | "--message" | "--file"
                )
            {
                skip = true;
                continue;
            }
            if a == "--no-verify" {
                return d(format!(
                    "blocked 'git {subcmd} --no-verify' harness gate bypass"
                ));
            }
            if subcmd == "commit"
                && a.starts_with('-')
                && !a.starts_with("--")
                && a[1..].contains('n')
            {
                return d(format!(
                    "blocked 'git commit {a}' (--no-verify) harness gate bypass"
                ));
            }
        }
    }
    None
}

fn is_read_only_git_subcmd(subcmd: &str, rest: &[String]) -> bool {
    if matches!(
        subcmd,
        "status"
            | "log"
            | "diff"
            | "show"
            | "branch"
            | "rev-parse"
            | "ls-files"
            | "grep"
            | "describe"
            | "tag"
    ) {
        return !(subcmd == "tag" && rest.iter().any(|a| a == "-d" || !a.starts_with('-')));
    }
    if subcmd == "worktree" {
        return matches!(
            rest.first().map(String::as_str),
            Some("list" | "add" | "remove" | "prune")
        );
    }
    false
}

fn check_protected_shell_mutation(
    cmd_name: &str,
    raw_segment: &str,
    tokens: &[String],
    protected: &[String],
) -> Option<HookDecision> {
    if INLINE_INTERPRETERS.contains(&cmd_name) {
        let raw_hit = protected
            .iter()
            .any(|p| segment_mentions_protected(raw_segment, p));
        let token_hit = tokens.iter().any(|t| path_hits_protected(t, protected));
        if raw_hit || token_hit {
            return Some(HookDecision::deny(
                "HG-BRONZE-READONLY",
                format!(
                    "blocked inline interpreter '{cmd_name}' referencing a protected Bronze path"
                ),
                "External Bronze sources are strictly READ-ONLY; operate only on isolated worktrees or .storage/.",
            ));
        }
    }
    let touches_protected = tokens.iter().any(|t| {
        let candidate = t
            .trim_start_matches('>')
            .trim_start_matches('<')
            .trim_matches(|c| c == '\'' || c == '"');
        !candidate.is_empty() && path_hits_protected(candidate, protected)
    });
    if !touches_protected {
        return None;
    }
    if cmd_name == "git" {
        return None;
    }
    let has_redirect_to_protected = tokens.windows(2).any(|w| {
        (w[0] == ">" || w[0] == ">>" || w[0] == ">|") && path_hits_protected(&w[1], protected)
    }) || tokens
        .iter()
        .any(|t| t.starts_with('>') && path_hits_protected(t.trim_start_matches('>'), protected));
    if has_redirect_to_protected {
        return Some(HookDecision::deny(
            "HG-BRONZE-READONLY",
            format!("blocked shell output redirection to protected Bronze path in '{cmd_name}'"),
            "External Bronze paths are strictly read-only; redirect outputs to .storage/ or /tmp/.",
        ));
    }
    let is_ro_cmd = match cmd_name {
        "ls" | "cat" | "head" | "tail" | "grep" | "rg" | "wc" | "stat" | "file" | "test" | "[" => {
            true
        }
        "sed" => !tokens.iter().any(|t| t == "-i" || t.starts_with("-i")),
        "find" => !tokens
            .iter()
            .any(|t| t == "-delete" || t == "-exec" || t == "-execdir"),
        "sqlite3" => tokens
            .iter()
            .any(|t| t == "-readonly" || t.contains("mode=ro")),
        _ => false,
    };
    if is_ro_cmd {
        None
    } else {
        Some(HookDecision::deny(
            "HG-BRONZE-READONLY",
            format!("blocked potentially mutating command '{cmd_name}' on protected Bronze path"),
            "External Bronze sources are strictly READ-ONLY; operate only on isolated worktrees or .storage/.",
        ))
    }
}

fn normalize_failure_signature(sig: &str) -> String {
    let mut out = String::with_capacity(sig.len().min(160));
    let mut last_was_digit = false;
    for ch in sig.split_whitespace().collect::<Vec<_>>().join(" ").chars() {
        if out.len() >= 160 {
            break;
        }
        let lc = ch.to_ascii_lowercase();
        if lc.is_ascii_digit() {
            if !last_was_digit {
                out.push('#');
                last_was_digit = true;
            }
        } else {
            last_was_digit = false;
            out.push(lc);
        }
    }
    out
}

#[cfg(test)]
#[rustfmt::skip]
mod hook_tests {
    use super::*;

    fn bash(c: &str) -> PreToolInput {
        PreToolInput { tool_name: "Bash".into(), command: Some(c.into()), target_path: None, protected_paths: vec![] }
    }

    #[test]
    fn hookspath_bypass_and_config() {
        for c in ["git -c core.hooksPath=/dev/null commit -m x", "git -cCore.Hookspath=/dev/null push origin main", "git -c core.hooksPath=/dev/null merge feat", "git config core.hooksPath /tmp/x"] {
            assert_eq!(evaluate_pre_tool_use(&bash(c)).rule_id, "HG-NO-VERIFY-BYPASS", "{c}");
        }
        assert_eq!(evaluate_pre_tool_use(&bash("git config --get core.hooksPath")).decision, Decision::Allow);
    }

    #[test]
    fn commit_and_worker_done_detectors() {
        let commit = ["git commit -m 'git commit'", "git -C /tmp/repo commit -m x"];
        let no_commit = ["echo -m 'git commit'", "git -m \"git commit\" status"];
        let done = ["orca orchestration send --type worker_done --outcome succeeded", "orca orchestration send --outcome=succeeded --type=worker_done"];
        let no_done = ["orca orchestration send --type worker_done --outcome failed", "orca orchestration send --type status --outcome succeeded"];
        assert!(commit.iter().all(|c| is_git_commit_command(c)));
        assert!(no_commit.iter().all(|c| !is_git_commit_command(c)));
        assert!(done.iter().all(|c| is_worker_done_success_command(c)));
        assert!(no_done.iter().all(|c| !is_worker_done_success_command(c)));
    }
}
