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
use std::path::Path;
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

/// Uncommitted paths plus files committed on this branch relative to the first
/// resolvable base (`main`, then `origin/main`). With no resolvable base the
/// uncommitted set alone is returned (SPEC-H42 T02f).
pub(crate) fn changed_paths_with_branch_commits(repo: &Path) -> Vec<String> {
    let mut out = collect_changed_paths(repo);
    let base = ["main", "origin/main"].into_iter().find(|r| {
        let (ok, _) = run_cmd_in(repo, "git", &["rev-parse", "--verify", "--quiet", r]);
        ok
    });
    if let Some(base) = base {
        let range = format!("{base}...HEAD");
        let (ok, diff) = run_cmd_in(repo, "git", &["diff", "--name-only", &range]);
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

/// Advisory PostToolUse path-scoped checks with per-file-hash debounce and bounded timeout.
pub(crate) fn maybe_run_post_checks(repo: &Path, payload: Option<&Value>) -> Option<String> {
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
    let cfg = crate::config::load_harness_config(repo).ok()??;
    if cfg.post_checks.is_empty() {
        return None;
    }
    let commands = select_verify_rules(&cfg.post_checks, std::slice::from_ref(&rel_path), true);
    if commands.is_empty() {
        return None;
    }
    let bytes = fs::read(&abs).ok()?;
    let file_hash = format!("blake3:{}", blake3::hash(&bytes).to_hex());
    let cache_path = repo.join(".storage/post_check_cache.json");
    let mut cache: HashMap<String, String> = fs::read_to_string(&cache_path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    if cache.get(&rel_path).is_some_and(|h| h == &file_hash) {
        return None;
    }
    cache.insert(rel_path, file_hash);
    if let Some(parent) = cache_path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(json) = serde_json::to_string(&cache) {
        let _ = fs::write(&cache_path, json);
    }
    for cmd in commands {
        let (ok, out) = run_cmd_timeout(repo, cmd, Duration::from_secs(5));
        if !ok {
            return Some(format_post_check_failure(cmd, &out));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn glob_semantics() {
        let cases = [
            ("src/a.rs", "src/*.rs", true),
            ("src/a/b.rs", "src/*.rs", false),
            ("src/a/b.rs", "src/**/*.rs", true),
            ("src/a.rs", "src/**/*.rs", true),
            ("./src/a.rs", "src/*.rs", true),
            (
                "src/copilot/ui/js/views/payouts.js",
                "src/copilot/ui/**",
                true,
            ),
            ("src/copilot/ui.js", "src/copilot/ui/**", false),
            ("harness.yaml", "harness.yaml", true),
            ("a/b/c.txt", "?/b/*.txt", true),
            ("ab/b/c.txt", "?/b/*.txt", false),
            ("crates/hkit-core/src/config.rs", "crates/**/*.rs", true),
        ];
        for (path, pattern, want) in cases {
            assert_eq!(
                path_matches_glob(path, pattern),
                want,
                "path={path} pattern={pattern}"
            );
        }
    }

    fn rule(paths: &[&str], run: &[&str]) -> PathCommandRule {
        PathCommandRule {
            paths: paths.iter().map(|s| (*s).to_string()).collect(),
            run: run.iter().map(|s| (*s).to_string()).collect(),
        }
    }

    #[test]
    fn selection_dedups_and_filters_by_changed_paths() {
        let rules = vec![
            rule(&["src/**/*.rs"], &["cargo test", "fmt"]),
            rule(&["tests/*.py"], &["cargo test", "pytest"]),
            rule(&["docs/**"], &["docs-check"]),
        ];
        let changed = vec!["src/lib.rs".to_string(), "tests/test_x.py".to_string()];
        assert_eq!(
            select_verify_rules(&rules, &changed, true),
            vec!["cargo test", "fmt", "pytest"]
        );
        assert_eq!(
            select_verify_rules(&rules, &[], false),
            vec!["cargo test", "fmt", "pytest", "docs-check"]
        );
    }

    #[test]
    fn js_only_diff_runs_matching_python_rule_and_passes() {
        use crate::verify::{run_verify_with, LayerInputs, VerifyOptions};
        use crate::LayerArg;
        let dir = std::env::temp_dir().join(format!("hkit-rules-diff-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(dir.join("packs"));
        let _ = fs::create_dir_all(dir.join("src/copilot/ui/js/views"));
        // Python-only stack, but the diff touches only a JS file; the matching
        // verify_rules command must still run and yield a PASS receipt.
        let pack = r##"{"language":"python","extensions":[".py"],"verify_commands":["echo format ok"],"symbol_prefixes":["def "],"suppression_markers":["# noqa"]}"##;
        let _ = fs::write(dir.join("packs/python.json"), pack);
        let _ = fs::write(
            dir.join("pyproject.toml"),
            "[project]\nname='fixture'\nversion='0.1.0'\n",
        );
        let js = dir.join("src/copilot/ui/js/views/payouts.js");
        let _ = fs::write(&js, "export const x = 0;\n");
        let harness = "version: 1\nproject_name: rules-diff\nstacks: [python]\nverify_rules:\n  - paths: [\"src/copilot/ui/**\"]\n    run: [\"echo 2 passed\"]\n";
        let _ = fs::write(dir.join("harness.yaml"), harness);
        // Make the JS file the only changed path in a real git repo.
        let _ = crate::run_cmd_in(&dir, "git", &["init", "-q"]);
        let _ = crate::run_cmd_in(&dir, "git", &["add", "-A"]);
        let _ = crate::run_cmd_in(
            &dir,
            "git",
            &[
                "-c",
                "user.email=a@b.c",
                "-c",
                "user.name=t",
                "commit",
                "-qm",
                "base",
            ],
        );
        let _ = fs::write(&js, "export const x = 1;\n");
        let opts = VerifyOptions {
            diff: true,
            force: false,
            ratchet: false,
            update_ratchet: false,
            layer: LayerArg::All,
            layers: LayerInputs::default(),
        };
        assert_eq!(run_verify_with(opts, &dir), 0, "rules-only diff must pass");
        let receipt: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(dir.join(".storage/receipts/latest.json")).unwrap_or_default(),
        )
        .unwrap_or_default();
        assert_eq!(receipt["verdict"], "PASS");
        assert_eq!(receipt["stacks_checked"][0], "python");
        assert_eq!(receipt["tests_passed"], 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn execute_rules_runs_command_and_counts_output() {
        let dir = std::env::temp_dir().join(format!("hkit-rules-exec-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let run = execute_rules(&dir, &["echo 3 passed, 0 failed"], |out| {
            crate::verify::count_test_outcomes(out, "failed")
        });
        assert!(run.ok);
        assert_eq!(run.passed, 3);
        assert_eq!(run.failed, 0);
        assert_eq!(run.commands, vec!["echo 3 passed, 0 failed"]);
        let bad = execute_rules(&dir, &["false"], |out| {
            crate::verify::count_test_outcomes(out, "failed")
        });
        assert!(!bad.ok);
        assert_eq!(bad.failed, 1);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn execute_rules_counts_exit_zero_without_counters_as_pass() {
        // `py_compile` / `node --check` / `hkit-verify-ui --offline` print no
        // pytest/cargo counters; an exit-0 rule must still count as one pass.
        let dir = std::env::temp_dir().join(format!("hkit-rules-zerocnt-{}", std::process::id()));
        let _ = fs::create_dir_all(&dir);
        let run = execute_rules(
            &dir,
            &[
                "echo PASS [verify/2] ui ok",
                "printf 'ok\\n'",
                "echo 2 passed",
            ],
            |out| crate::verify::count_test_outcomes(out, "failed"),
        );
        assert!(run.ok);
        assert_eq!(run.passed, 4, "two counter-less passes + 2 parsed: {run:?}");
        assert_eq!(run.failed, 0);
        // A failing counter-less command still counts as failed, not passed.
        let bad = execute_rules(&dir, &["false"], |out| {
            crate::verify::count_test_outcomes(out, "failed")
        });
        assert!(!bad.ok);
        assert_eq!(bad.passed, 0);
        assert_eq!(bad.failed, 1);
        // Zero commands running at all keeps passed == 0 (fail-closed zero-tests).
        let none = execute_rules(&dir, &[], |out| {
            crate::verify::count_test_outcomes(out, "failed")
        });
        assert!(none.ok);
        assert_eq!(none.passed, 0);
        assert_eq!(none.failed, 0);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rules_only_diff_with_counterless_pass_command_yields_pass_receipt() -> Result<(), String> {
        // LiveBench u1-style: verify_rules are `py_compile`/`hkit-verify-ui`, whose
        // output has no test counters; the receipt must still be PASS with
        // tests_passed >= 1 so `hook stop` does not hit HG-STOP-ZERO-TESTS.
        use crate::verify::{run_verify_with, LayerInputs, VerifyOptions};
        use crate::LayerArg;
        let dir = std::env::temp_dir().join(format!("hkit-rules-nocnt-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(dir.join("packs"));
        let _ = fs::create_dir_all(dir.join("src/copilot/ui"));
        let pack = r##"{"language":"python","extensions":[".py"],"verify_commands":["echo format ok"],"symbol_prefixes":["def "],"suppression_markers":["# noqa"]}"##;
        let _ = fs::write(dir.join("packs/python.json"), pack);
        let _ = fs::write(
            dir.join("pyproject.toml"),
            "[project]\nname='fixture'\nversion='0.1.0'\n",
        );
        let js = dir.join("src/copilot/ui/app.js");
        let _ = fs::write(&js, "export const x = 0;\n");
        let harness = "version: 1\nproject_name: nocnt\nstacks: [python]\nverify_rules:\n  - paths: [\"src/copilot/ui/**\"]\n    run: [\"echo PASS [verify/2] ui ok\"]\n";
        let _ = fs::write(dir.join("harness.yaml"), harness);
        // Keep derived state out of the working-tree hash, as the real repo does.
        let _ = fs::write(dir.join(".gitignore"), ".storage/\n");
        let _ = crate::run_cmd_in(&dir, "git", &["init", "-q"]);
        let _ = crate::run_cmd_in(&dir, "git", &["add", "-A"]);
        let _ = crate::run_cmd_in(
            &dir,
            "git",
            &[
                "-c",
                "user.email=a@b.c",
                "-c",
                "user.name=t",
                "commit",
                "-qm",
                "base",
            ],
        );
        let _ = fs::write(&js, "export const x = 1;\n");
        let opts = VerifyOptions {
            diff: true,
            force: false,
            ratchet: false,
            update_ratchet: false,
            layer: LayerArg::All,
            layers: LayerInputs::default(),
        };
        assert_eq!(
            run_verify_with(opts, &dir),
            0,
            "counter-less passing rule must PASS"
        );
        let receipt: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(dir.join(".storage/receipts/latest.json")).unwrap_or_default(),
        )
        .unwrap_or_default();
        assert_eq!(receipt["verdict"], "PASS");
        assert!(
            receipt["tests_passed"].as_u64().unwrap_or(0) >= 1,
            "tests_passed must be >= 1: {receipt}"
        );
        assert!(
            receipt["tests_run"].as_u64().unwrap_or(0) >= 1,
            "tests_run must be >= 1: {receipt}"
        );
        assert_eq!(receipt["tests_failed"], 0);
        // The same receipt must satisfy the Stop gate (`hook stop`) without
        // HG-STOP-ZERO-TESTS / HG-STOP-VERDICT-FAIL.
        let r: hkit_core::EvidenceReceipt =
            serde_json::from_value(receipt.clone()).map_err(|e| e.to_string())?;
        let tree = crate::hook_state::compute_working_tree_hash(&dir);
        let gate = hkit_core::evaluate_stop_gate(Some(&r), &tree, 3600, r.epoch_secs);
        assert_eq!(
            gate.decision,
            hkit_core::Decision::Allow,
            "stop gate must allow a rules-only PASS receipt: {} ({})",
            gate.rule_id,
            gate.reason
        );
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn post_checks_run_on_edit_truncate_and_debounce_by_hash() {
        let dir = std::env::temp_dir().join(format!("hkit-postchk-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(dir.join("src/copilot/ui"));
        let target = dir.join("src/copilot/ui/app.js");
        let _ = fs::write(&target, "const bad = 1;\n");
        let harness = "version: 1\nproject_name: pc\npost_checks:\n  - paths: [\"src/copilot/ui/**\"]\n    run: [\"echo line1 && echo line2 && false\"]\n";
        let _ = fs::write(dir.join("harness.yaml"), harness);
        let read_payload = serde_json::json!({"tool_name": "read", "tool_input": {"filePath": "src/copilot/ui/app.js"}});
        assert!(maybe_run_post_checks(&dir, Some(&read_payload)).is_none());

        let edit_payload = serde_json::json!({"tool_name": "edit", "tool_input": {"filePath": "src/copilot/ui/app.js"}});
        let first = maybe_run_post_checks(&dir, Some(&edit_payload));
        assert!(
            first.is_some(),
            "failing post_check must emit advisory context"
        );
        let msg = first.unwrap_or_default();
        assert!(msg.starts_with("[hkit post-check]"), "{msg}");
        assert!(msg.len() <= 600);
        // Same content hash is debounced on immediate retry.
        assert!(maybe_run_post_checks(&dir, Some(&edit_payload)).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    // SPEC-H44:AC-4 - diff selection comes from pack manifests and extensions.
    #[test]
    fn h44_diff_filter_follows_pack_manifests_and_extensions() {
        let dir = std::env::temp_dir().join(format!("hkit-rules-h44-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(dir.join("packs"));
        let go = r##"{"language":"go","extensions":[".go"],"manifests":["go.mod"],"verify_commands":["go test ./..."],"symbol_prefixes":["func "],"suppression_markers":["//nolint"]}"##;
        let _ = fs::write(dir.join("packs/go.json"), go);
        let _ = crate::run_cmd_in(&dir, "git", &["init", "-q"]);
        let _ = crate::run_cmd_in(&dir, "git", &["add", "-A"]);
        let _ = crate::run_cmd_in(
            &dir,
            "git",
            &[
                "-c",
                "user.email=a@b.c",
                "-c",
                "user.name=t",
                "commit",
                "-qm",
                "base",
            ],
        );
        let packs = crate::verify::load_active_packs(&dir).unwrap_or_default();
        let stacks = vec!["rust".to_string(), "python".to_string(), "go".to_string()];
        let cases: [(&str, &[&str]); 5] = [
            ("Cargo.toml", &["rust"]),
            ("pyproject.toml", &["python"]),
            ("go.mod", &["go"]),
            ("main.go", &["go"]),
            ("schemas/x.json", &["rust", "python", "go"]),
        ];
        for (path, want) in cases {
            let full = dir.join(path);
            if let Some(parent) = full.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let _ = fs::write(&full, "x\n");
            assert_eq!(
                filter_stacks_for_diff(&dir, &stacks, &packs),
                want.iter().map(|s| (*s).to_string()).collect::<Vec<_>>(),
                "{path}"
            );
            let _ = fs::remove_file(&full);
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn nested_verify_guard_uses_injected_probe() {
        let watched = SEATBELT_DEPENDENT_FILES[3].to_string();
        let changed = vec![watched.clone(), "docs/notes.md".to_string()];
        assert!(nested_verify_changed(&changed, Some(true)));
        assert!(!nested_verify_changed(&changed, Some(false)));
        assert!(!nested_verify_changed(&changed, None));
        assert!(!nested_verify_changed(
            &["docs/notes.md".to_string()],
            Some(true)
        ));
        assert!(nested_verify_changed(&[format!("./{watched}")], Some(true)));
        assert_eq!(SEATBELT_DEPENDENT_FILES.len(), 10);
        for jail_path in [
            "data-ml/src/hkit_data/reporting.py",
            "data-ml/tests/test_wave7.py",
        ] {
            assert!(nested_verify_changed(&[jail_path.to_string()], Some(true)));
        }
    }

    #[test]
    fn changed_paths_include_branch_committed_seatbelt_files() {
        let dir = std::env::temp_dir().join(format!("hkit-rules-branch-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        let git = |args: &[&str]| run_cmd_in(&dir, "git", args);
        let commit = |msg: &str| {
            git(&[
                "-c",
                "user.email=a@b.c",
                "-c",
                "user.name=t",
                "commit",
                "-qm",
                msg,
            ])
        };
        let watched = SEATBELT_DEPENDENT_FILES[3]; // crates/hkit-cli/src/bronze_os.rs
        let watched_abs = dir.join(watched);
        if let Some(parent) = watched_abs.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = git(&["init", "-q"]);
        let _ = git(&["checkout", "-q", "-b", "main"]);
        let _ = fs::write(&watched_abs, "base\n");
        let _ = git(&["add", "-A"]);
        assert!(commit("base").0);
        let _ = git(&["checkout", "-q", "-b", "work"]);
        let _ = fs::write(&watched_abs, "changed on branch\n");
        let _ = git(&["add", "-A"]);
        assert!(commit("branch").0);
        // Clean tree: uncommitted paths are empty, the committed diff is not.
        let changed = changed_paths_with_branch_commits(&dir);
        assert!(changed.iter().any(|p| p == watched), "{changed:?}");
        assert!(nested_verify_changed(&changed, Some(true)));
        assert!(!nested_verify_changed(&changed, Some(false)));
        let _ = fs::remove_dir_all(&dir);
    }
}
