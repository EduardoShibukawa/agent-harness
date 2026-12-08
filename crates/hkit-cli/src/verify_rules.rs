//! Path-scoped verify rules from `harness.yaml`: glob matching, rule selection,
//! command execution, and the Stop-hook post-check entry point.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::verify::ActivePack;
use crate::{collect_changed_paths, rel, run_cmd_in};
use hkit_core::{HarnessConfig, PathCommandRule};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// Outcome of executing one set of selected commands.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct RuleRun {
    pub ok: bool,
    pub passed: u64,
    pub failed: u64,
    pub commands: Vec<String>,
    pub logs: String,
}

/// Files whose tests/profiles depend on an unsandboxed Seatbelt environment (SPEC-H42 T02d).
/// `reporting.py` is the only caller of `enter_jail` and `test_wave7.py` runs the jailed CLI;
/// `medallion.py` is not listed because its pipeline still runs in-process when nested.
pub(crate) const SEATBELT_DEPENDENT_FILES: [&str; 10] = [
    "data-ml/src/hkit_data/bronze_jail.py",
    "data-ml/tests/test_bronze_jail.py",
    "crates/hkit-cli/src/bronze_os.rs",
    "crates/hkit-cli/src/bronze_os_tests.rs",
    "adapters/agent_shim.ts",
    "crates/hkit-cli/src/agent_shim_tests.rs",
    "crates/hkit-cli/tests/bronze_os_layer.rs",
    "crates/hkit-cli/tests/fixtures/bronze_os_replay.tsv",
    "data-ml/src/hkit_data/reporting.py",
    "data-ml/tests/test_wave7.py",
];
pub(crate) const NESTED_VERIFY_MESSAGE: &str = "Seatbelt-dependent files changed inside a sandboxed agent; run hkit verify from the owner's unwrapped shell";

/// True when a nested sandbox is applying and one of the Seatbelt-dependent files changed.
/// `nested` is injectable so tests never need a real nested sandbox.
pub(crate) fn nested_verify_changed(changed: &[String], nested: Option<bool>) -> bool {
    nested == Some(true)
        && changed.iter().any(|p| {
            let p = p.trim_start_matches("./");
            SEATBELT_DEPENDENT_FILES.contains(&p)
        })
}

/// Validate a candidate base ref string. Returns the validated ref if it passes
/// all safety checks, otherwise None.
fn validate_base_ref(cur_branch: &str, candidate: &str) -> Option<String> {
    let c = candidate.trim();
    if c.is_empty() {
        return None;
    }
    // Reject flag-like values
    if c.starts_with('-') {
        return None;
    }
    // Reject path traversal, whitespace, control chars, and git revision syntax
    if c.contains("..")
        || c.chars().any(|ch| ch.is_whitespace() || ch.is_control())
        || c.chars()
            .any(|ch| matches!(ch, ':' | '^' | '~' | '@' | '?' | '*' | '[' | '\\'))
    {
        return None;
    }
    // Must be a fully qualified ref under refs/heads/ or refs/remotes/
    if !(c.starts_with("refs/heads/") || c.starts_with("refs/remotes/")) {
        return None;
    }
    // Reject self-reference
    if c == format!("refs/heads/{cur_branch}") || c == "HEAD" {
        return None;
    }
    Some(c.to_string())
}

/// Resolve a candidate ref to the merge-base commit OID with HEAD.
/// Returns the 40-char (SHA-1) or 64-char (SHA-256) hex OID of the merge base.
fn resolve_base_commit(repo: &Path, candidate: &str) -> Option<String> {
    // First validate the candidate ref exists and is a commit-ish.
    let (ok, out) = run_cmd_in(
        repo,
        "git",
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            "--end-of-options",
            &format!("{candidate}^{{commit}}"),
        ],
    );
    if !ok {
        return None;
    }
    let candidate_oid = out.lines().next()?.trim();
    // Validate OID: 40 hex chars (SHA-1) or 64 hex chars (SHA-256)
    if !(candidate_oid.len() == 40 || candidate_oid.len() == 64)
        || !candidate_oid.chars().all(|c| c.is_ascii_hexdigit())
    {
        return None;
    }
    // Find the merge base between the candidate and HEAD.
    // This gives the commit at which the worktree diverged from the base branch.
    let (ok, out) = run_cmd_in(
        repo,
        "git",
        &["merge-base", "--end-of-options", candidate_oid, "HEAD"],
    );
    if !ok {
        return None;
    }
    let merge_base_oid = out.lines().next()?.trim();
    // Validate OID: 40 hex chars (SHA-1) or 64 hex chars (SHA-256)
    if !(merge_base_oid.len() == 40 || merge_base_oid.len() == 64)
        || !merge_base_oid.chars().all(|c| c.is_ascii_hexdigit())
    {
        return None;
    }
    Some(merge_base_oid.to_string())
}

/// Resolve the base commit OID for diff: worktree's configured base, then `main`, then `origin/main`.
/// Returns the first commit OID that validates and is an ancestor of HEAD.
pub(crate) fn diff_base(repo: &Path) -> Option<String> {
    // 1. Try worktree's configured base: branch.<current>.base (local config only)
    let (ok, cur) = run_cmd_in(repo, "git", &["symbolic-ref", "--quiet", "--short", "HEAD"]);
    if ok {
        let cur = cur.trim();
        if !cur.is_empty() {
            let (ok, base) = run_cmd_in(
                repo,
                "git",
                &["config", "--local", "--get", &format!("branch.{cur}.base")],
            );
            if ok {
                // Take only the first stdout line (run_cmd_in merges stderr)
                let base = base.lines().next().unwrap_or("").trim();
                if let Some(validated) = validate_base_ref(cur, base) {
                    if let Some(oid) = resolve_base_commit(repo, &validated) {
                        return Some(oid);
                    }
                }
            }
        }
    }
    // 2. Fallback: main
    if let Some(oid) = resolve_base_commit(repo, "main") {
        return Some(oid);
    }
    // 3. Fallback: origin/main
    if let Some(oid) = resolve_base_commit(repo, "origin/main") {
        return Some(oid);
    }
    None
}

/// Uncommitted paths plus files committed on this branch relative to the first
/// resolvable base (worktree base, then `main`, then `origin/main`). With no
/// resolvable base the uncommitted set alone is returned (SPEC-H42 T02f).
pub(crate) fn changed_paths_with_branch_commits(repo: &Path) -> Vec<String> {
    let mut out = collect_changed_paths(repo);
    if let Some(base_oid) = diff_base(repo) {
        let range = format!("{base_oid}...HEAD");
        let (ok, diff) = run_cmd_in(
            repo,
            "git",
            &["diff", "--name-only", "--end-of-options", &range, "--"],
        );
        if ok {
            for line in diff.lines() {
                let p = line.trim();
                if !p.is_empty() && !out.iter().any(|x| x == p) {
                    out.push(p.to_string());
                }
            }
        }
    }
    out
}

/// Match `path` against a glob with `/` separators.
///
/// `*`/`?` never cross `/`; `**` matches any characters including `/`.
/// A leading `./` on either side is ignored.
pub(crate) fn path_matches_glob(path: &str, pattern: &str) -> bool {
    let norm = |s: &str| {
        let s = s.replace('\\', "/");
        s.trim_start_matches("./").to_string()
    };
    let p_norm = norm(path);
    let g_norm = norm(pattern);
    let p: Vec<&str> = p_norm.split('/').filter(|seg| !seg.is_empty()).collect();
    let g: Vec<&str> = g_norm.split('/').filter(|seg| !seg.is_empty()).collect();
    let (n, m) = (g.len(), p.len());
    // dp[i][j]: first i pattern segments match first j path segments.
    let mut dp = vec![vec![false; m + 1]; n + 1];
    dp[0][0] = true;
    for i in 1..=n {
        for j in 0..=m {
            dp[i][j] = if g[i - 1] == "**" {
                // `**` matches zero segments, or one more (crossing `/`).
                dp[i - 1][j] || (j > 0 && dp[i][j - 1])
            } else {
                j > 0 && dp[i - 1][j - 1] && segment_matches(g[i - 1], p[j - 1])
            };
        }
    }
    dp[n][m]
}

/// Match a single path segment with `*` (zero+ chars) and `?` (one char).
fn segment_matches(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star, mut match_idx) = (None, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = Some(pi);
            match_idx = ti;
            pi += 1;
        } else if let Some(si) = star {
            match_idx += 1;
            ti = match_idx;
            pi = si + 1;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Select command strings in stable, deduplicated order.
///
/// Non-diff mode selects every rule command; diff mode selects commands from
/// rules whose `paths` match any changed path.
pub(crate) fn select_verify_rules<'a>(
    rules: &'a [PathCommandRule],
    changed: &[String],
    diff_only: bool,
) -> Vec<&'a str> {
    let mut out: Vec<&str> = Vec::new();
    for rule in rules {
        let selected = !diff_only
            || changed
                .iter()
                .any(|p| rule.paths.iter().any(|g| path_matches_glob(p, g)));
        if selected {
            for cmd in &rule.run {
                if !out.contains(&cmd.as_str()) {
                    out.push(cmd.as_str());
                }
            }
        }
    }
    out
}

fn run_rule_cmd(dir: &Path, cmd: &str) -> (bool, String) {
    let shell_chars = ['&', ';', '|', '\'', '"', '='];
    if cmd.contains(shell_chars) {
        return run_cmd_in(dir, "sh", &["-c", cmd]);
    }
    let parts: Vec<&str> = cmd.split_whitespace().collect();
    match parts.split_first() {
        Some((bin, args)) => run_cmd_in(dir, bin, args),
        None => (false, "empty command\n".to_string()),
    }
}

/// Execute selected command strings in `dir`, counting test outcomes from each.
pub(crate) fn execute_rules(
    dir: &Path,
    commands: &[&str],
    count_outcomes: fn(&str) -> (u64, u64),
) -> RuleRun {
    let mut run = RuleRun {
        ok: true,
        ..RuleRun::default()
    };
    for cmd in commands {
        let (ok, out) = run_rule_cmd(dir, cmd);
        let (p, f) = count_outcomes(&out);
        run.passed += p;
        run.failed += f;
        if !ok {
            run.ok = false;
            if p == 0 && f == 0 {
                run.failed += 1;
            }
        } else if p == 0 && f == 0 {
            // An exit-0 command with no parseable test counters (e.g.
            // `python3 -m py_compile …`, `node --check …`, `hkit-verify-ui --offline`
            // printing `PASS [verify/2] …`) still counts as one passing check, so a
            // rules-only PASS is never mistaken for zero tests run. Zero commands
            // running at all still yields `passed == 0` (fail-closed).
            run.passed += 1;
        }
        run.commands.push((*cmd).to_string());
        run.logs.push_str(&out);
    }
    run
}

/// Compute the (passed, failed) increment for stackless verify_rules.
/// - If the rule run failed and produced no counters, count 1 failure.
/// - If the rule run succeeded, we are in a stackless context, nothing was
///   counted yet, and at least one command ran, count each command as a pass.
/// - Otherwise, use the counters returned by `execute_rules` unchanged.
pub(crate) fn rule_outcome_counts(
    stackless: bool,
    counted_so_far: (u64, u64),
    ok: bool,
    passed: u64,
    failed: u64,
    n_cmds: usize,
) -> (u64, u64) {
    if !ok && passed == 0 && failed == 0 {
        (0, 1)
    } else if ok
        && stackless
        && passed == 0
        && failed == 0
        && counted_so_far == (0, 0)
        && n_cmds > 0
    {
        (n_cmds as u64, 0)
    } else {
        (passed, failed)
    }
}

/// Declared stacks, or detected ones when absent, failing closed on a name with no pack.
pub(crate) fn resolve_declared_stacks(
    cfg: Option<&HarnessConfig>,
    packs: &[ActivePack],
    repo: &Path,
) -> Result<Vec<String>, String> {
    let stacks = cfg
        .and_then(|c| c.stacks.clone())
        .unwrap_or_else(|| crate::verify::detect_repo_stacks(repo));
    if let Some(name) = stacks
        .iter()
        .find(|s| !packs.iter().any(|p| &p.language == *s))
    {
        return Err(format!(
            "unknown stack '{name}': no language pack declares it (add packs/{name}.json)"
        ));
    }
    Ok(stacks)
}

/// Narrow `stacks` to those whose pack manifests or extensions appear among `changed` paths.
/// Shared config changes and an empty diff keep all stacks (no narrowing).
pub(crate) fn filter_stacks_for_diff(
    repo: &Path,
    stacks: &[String],
    packs: &[ActivePack],
) -> Vec<String> {
    let changed = collect_changed_paths(repo);
    let touches_shared = changed.iter().any(|p| {
        p.starts_with("schemas/")
            || p.starts_with("adapters/")
            || p.starts_with("packs/")
            || p == "harness.yaml"
    });
    if changed.is_empty() || touches_shared {
        return stacks.to_vec();
    }
    let filtered: Vec<String> = stacks
        .iter()
        .filter(|stack| {
            packs
                .iter()
                .find(|p| &p.language == *stack)
                .is_some_and(|pack| {
                    changed.iter().any(|path| {
                        pack.manifests.iter().any(|m| path.ends_with(m.as_str()))
                            || pack.extensions.iter().any(|e| path.ends_with(e.as_str()))
                    })
                })
        })
        .cloned()
        .collect();
    if filtered.is_empty() {
        stacks.to_vec()
    } else {
        filtered
    }
}

fn run_cmd_timeout(dir: &Path, cmd: &str, timeout: Duration) -> (bool, String) {
    let tmp = std::env::temp_dir().join(format!("hkit-pc-{}.log", std::process::id()));
    let Ok(out_file) = fs::File::create(&tmp) else {
        return (true, String::new());
    };
    let Ok(err_file) = out_file.try_clone() else {
        let _ = fs::remove_file(&tmp);
        return (true, String::new());
    };
    let Ok(mut child) = Command::new("sh")
        .args(["-c", cmd])
        .current_dir(dir)
        .stdout(Stdio::from(out_file))
        .stderr(Stdio::from(err_file))
        .spawn()
    else {
        let _ = fs::remove_file(&tmp);
        return (false, format!("failed to spawn post-check: {cmd}"));
    };
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break Some(st),
            Ok(None) if start.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(20)),
            Err(_) => break None,
        }
    };
    let raw = fs::read_to_string(&tmp).unwrap_or_default();
    let _ = fs::remove_file(&tmp);
    match status {
        Some(st) if st.success() => (true, raw),
        Some(_) => (false, raw),
        None => (
            false,
            format!("timed out after {}s\n{raw}", timeout.as_secs()),
        ),
    }
}

fn format_post_check_failure(cmd: &str, raw: &str) -> String {
    let mut lines: Vec<&str> = raw
        .lines()
        .filter(|l| !l.trim().is_empty())
        .take(8)
        .collect();
    if lines.is_empty() {
        lines.push("exited non-zero");
    }
    let body = format!("[hkit post-check] '{cmd}' failed:\n{}", lines.join("\n"));
    body.chars().take(600).collect()
}

fn touched_repo_file(repo: &Path, payload: Option<&Value>) -> Option<(String, PathBuf)> {
    let norm = hkit_core::normalize_hook_payload(payload?);
    if norm.tool_name.is_empty() || !hkit_core::is_mutating_tool(&norm.tool_name) {
        return None;
    }
    let raw_path = norm
        .target_path
        .or_else(|| crate::hook_state::extract_touched_path(payload))?;
    let abs = if Path::new(&raw_path).is_absolute() {
        Path::new(&raw_path).to_path_buf()
    } else {
        repo.join(&raw_path)
    };
    let rel_path = rel(repo, &abs);
    if rel_path.starts_with("..") {
        return None;
    }
    Some((rel_path, abs))
}

fn debounce_file_hash(cache_path: &Path, rel_path: &str, bytes: &[u8]) -> bool {
    let file_hash = format!("blake3:{}", blake3::hash(bytes).to_hex());
    let mut cache: HashMap<String, String> = fs::read_to_string(cache_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    if cache.get(rel_path).is_some_and(|h| h == &file_hash) {
        return false;
    }
    cache.insert(rel_path.to_string(), file_hash);
    if let Some(parent) = cache_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string(&cache) {
        let _ = fs::write(cache_path, json);
    }
    true
}

fn has_intra_file_dup_block(src: &str, window: usize) -> bool {
    let norm: Vec<String> = src
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|s| !s.is_empty() && !s.starts_with(['#', '/']))
        .collect();
    if norm.len() < window * 2 {
        return false;
    }
    let mut first_seen: HashMap<Vec<String>, usize> = HashMap::new();
    for i in 0..=norm.len() - window {
        let slice = &norm[i..i + window];
        if slice.iter().map(String::len).sum::<usize>() < 40 {
            continue;
        }
        if let Some(&prev) = first_seen.get(slice) {
            if i >= prev + window {
                return true;
            }
        } else {
            first_seen.insert(slice.to_vec(), i);
        }
    }
    false
}

pub(crate) fn maybe_check_code_quality(
    repo: &Path,
    payload: Option<&Value>,
) -> Option<(String, String, String)> {
    let (rel_path, abs) = touched_repo_file(repo, payload)?;
    let ext = Path::new(&rel_path).extension().and_then(|e| e.to_str())?;
    if !matches!(ext, "py" | "rs" | "ts" | "tsx" | "js" | "jsx")
        || hkit_core::is_test_path(&rel_path)
    {
        return None;
    }
    let bytes = fs::read(&abs).ok()?;
    if !debounce_file_hash(
        &repo.join(".storage/cq_check_cache.json"),
        &rel_path,
        &bytes,
    ) {
        return None;
    }
    let src = String::from_utf8_lossy(&bytes);
    let budget = crate::config::load_harness_config(repo)
        .ok()
        .flatten()
        .map(|c| c.slop_budget)
        .unwrap_or_default();
    let c = hkit_core::analyze_source_complexity(&rel_path, &src);
    let suppressions = src
        .lines()
        .filter(|l| {
            ["# noqa", "# type: ignore", "@ts-expect-error", "#[allow("]
                .iter()
                .any(|m| l.contains(m))
        })
        .count() as u32;
    let mut rule_id: Option<&str> = None;
    let mut issues: Vec<String> = Vec::new();
    if c.max_function_lines > 45 {
        rule_id.get_or_insert("HG-RATCHET-FUNCTION-LINES");
        issues.push(format!(
            "function {} lines (target <= 45)",
            c.max_function_lines
        ));
    }
    if c.max_nesting_depth > 4 {
        rule_id.get_or_insert("HG-RATCHET-NESTING");
        issues.push(format!(
            "nesting depth {} (target <= 4)",
            c.max_nesting_depth
        ));
    }
    if suppressions > budget.max_suppressions {
        rule_id.get_or_insert("HG-RATCHET-SUPPRESSIONS");
        issues.push(format!(
            "{suppressions} suppressions (budget <= {})",
            budget.max_suppressions
        ));
    }
    if has_intra_file_dup_block(&src, 5) {
        rule_id.get_or_insert("HG-RATCHET-DUPLICATE-BLOCKS");
        issues.push("duplicated 5+ line block".to_string());
    }
    let primary = rule_id?;
    let msg = format!("[hkit code-quality] ({primary}) {rel_path}: {}. Refactor into smaller cohesive helpers or flatten nesting.", issues.join("; ")).chars().take(600).collect();
    Some((primary.to_string(), rel_path, msg))
}

/// Advisory PostToolUse path-scoped checks with per-file-hash debounce and bounded timeout.
pub(crate) fn maybe_run_post_checks(repo: &Path, payload: Option<&Value>) -> Option<String> {
    let (rel_path, abs) = touched_repo_file(repo, payload)?;
    let cfg = crate::config::load_harness_config(repo).ok()??;
    if cfg.post_checks.is_empty() {
        return None;
    }
    let commands = select_verify_rules(&cfg.post_checks, std::slice::from_ref(&rel_path), true);
    if commands.is_empty() {
        return None;
    }
    let bytes = fs::read(&abs).ok()?;
    if !debounce_file_hash(
        &repo.join(".storage/post_check_cache.json"),
        &rel_path,
        &bytes,
    ) {
        return None;
    }
    for cmd in commands {
        let (ok, out) = run_cmd_timeout(repo, cmd, Duration::from_secs(5));
        if !ok {
            return Some(format_post_check_failure(cmd, &out));
        }
    }
    None
}

/// Edit-time hard-cap hint: check if a mutated source file exceeds the per-file line budget.
/// Returns (rel_path, hint_message) when the file is in scan roots, not a test, content changed,
/// and lines > budget.max_file_lines. The message is capped at 600 chars.
pub(crate) fn maybe_check_file_budget(
    repo: &Path,
    payload: Option<&Value>,
) -> Option<(String, String)> {
    let (rel_path, abs) = touched_repo_file(repo, payload)?;
    // Only scan roots (per harness.yaml slop_budget.scan_roots or builtins).
    let cfg = crate::config::load_harness_config(repo).ok()??;
    let budget = &cfg.slop_budget;
    if !crate::verify::is_slop_scan_path(repo, &abs, &budget.scan_roots) {
        return None;
    }
    // Skip test files.
    if hkit_core::is_test_path(&rel_path) {
        return None;
    }
    let bytes = fs::read(&abs).ok()?;
    // Debounce on content hash (separate cache from post_checks and code_quality).
    if !debounce_file_hash(
        &repo.join(".storage/file_budget_cache.json"),
        &rel_path,
        &bytes,
    ) {
        return None;
    }
    let src = String::from_utf8_lossy(&bytes);
    let lines = src.lines().count() as u32;
    if lines <= budget.max_file_lines {
        return None;
    }
    let msg = format!(
        "[hkit] (HG-RATCHET-FILE-LINES) {}: {} lines (budget <= {}); split or trim before verify.",
        rel_path, lines, budget.max_file_lines
    )
    .chars()
    .take(600)
    .collect();
    Some((rel_path.to_string(), msg))
}

pub(crate) fn dispatch_quality_hints(
    repo: &Path,
    payload: Option<&Value>,
    cq_mode: hkit_core::features::Mode,
    shadows: &mut Vec<(hkit_core::HookDecision, Option<String>)>,
) -> Option<crate::hints::HintDelivery> {
    if cq_mode == hkit_core::features::Mode::Off {
        return None;
    }
    let fb = maybe_check_file_budget(repo, payload);
    let cq = maybe_check_code_quality(repo, payload);
    match (fb, cq) {
        (Some((fb_path, fb_msg)), Some((cq_id, _cq_path, cq_msg))) => {
            let merged_text = format!("{}\n{}", fb_msg, cq_msg);
            match cq_mode {
                hkit_core::features::Mode::Deny => Some(crate::hints::HintDelivery {
                    id: "HG-RATCHET-FILE-LINES".to_string(),
                    text: merged_text,
                    kind: "file_budget",
                    paths: vec![fb_path],
                }),
                hkit_core::features::Mode::Shadow => {
                    let fb_decision = hkit_core::HookDecision::deny(
                        "HG-RATCHET-FILE-LINES",
                        fb_msg,
                        "Split or trim the file.".to_string(),
                    );
                    shadows.push((fb_decision, None));
                    let cq_decision = hkit_core::HookDecision::deny(
                        &cq_id,
                        cq_msg,
                        "Refactor to satisfy code_quality thresholds.".to_string(),
                    );
                    shadows.push((cq_decision, None));
                    None
                }
                hkit_core::features::Mode::Off => None,
            }
        }
        (Some((fb_path, fb_msg)), None) => match cq_mode {
            hkit_core::features::Mode::Deny => Some(crate::hints::HintDelivery {
                id: "HG-RATCHET-FILE-LINES".to_string(),
                text: fb_msg,
                kind: "file_budget",
                paths: vec![fb_path],
            }),
            hkit_core::features::Mode::Shadow => {
                let decision = hkit_core::HookDecision::deny(
                    "HG-RATCHET-FILE-LINES",
                    fb_msg,
                    "Split or trim the file.".to_string(),
                );
                shadows.push((decision, None));
                None
            }
            hkit_core::features::Mode::Off => None,
        },
        (None, Some((cq_id, cq_path, cq_msg))) => match cq_mode {
            hkit_core::features::Mode::Deny => Some(crate::hints::HintDelivery {
                id: cq_id,
                text: cq_msg,
                kind: "code_quality",
                paths: vec![cq_path],
            }),
            hkit_core::features::Mode::Shadow => {
                let decision = hkit_core::HookDecision::deny(
                    &cq_id,
                    cq_msg,
                    "Refactor to satisfy code_quality thresholds.".to_string(),
                );
                shadows.push((decision, None));
                None
            }
            hkit_core::features::Mode::Off => None,
        },
        (None, None) => None,
    }
}

#[cfg(test)]
#[path = "verify_rules_tests.rs"]
mod tests;
