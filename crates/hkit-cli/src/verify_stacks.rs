//! Stack command execution and test outcome counting.
//! Split from verify.rs per SPEC-H52 T01a.

use crate::{
    run_cmd_in,
    verify::{find_manifest_dir, ActivePack},
};
use hkit_core::{HarnessConfig, OutcomeCounting};
use std::collections::HashMap;
#[cfg(test)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

/// Result of running all commands for a detected stack.
#[derive(Debug, Clone)]
pub(crate) struct StackRun {
    pub ok: bool,
    pub passed: u64,
    pub failed: u64,
    pub no_tests: Vec<String>,
    pub logs: String,
    pub cmds_ran: Vec<String>,
}

/// Run a whitespace-split shell command string in `dir`, returning per-command outcome.
pub(crate) fn run_command_string(dir: &Path, command: &str) -> (bool, String) {
    let parts: Vec<&str> = command.split_whitespace().collect();
    let Some((bin, args)) = parts.split_first() else {
        return (false, "empty command\n".to_string());
    };
    run_cmd_in(dir, bin, args)
}

/// Sum `X passed / Y failed` windows in one line.
pub(crate) fn count_line(line: &str, failed_word: &str) -> (u64, u64) {
    let cleaned = line.replace([',', ';'], " ");
    let parts: Vec<&str> = cleaned.split_whitespace().collect();
    let mut counts = (0u64, 0u64);
    for win in parts.windows(2) {
        if let Ok(n) = win[0].parse::<u64>() {
            if win[1] == "passed" {
                counts.0 += n;
            } else if win[1] == failed_word || matches!(win[1], "failed" | "error" | "errors") {
                counts.1 += n;
            }
        }
    }
    counts
}

/// Count `X passed / Y failed` test results; cargo emits one line per crate,
/// falling back to pytest-style summaries (scanned bottom-up).
pub(crate) fn count_test_outcomes(output: &str, failed_word: &str) -> (u64, u64) {
    let mut passed = 0u64;
    let mut failed = 0u64;
    for line in output.lines().filter(|l| l.contains("test result:")) {
        let (p, f) = count_line(line, failed_word);
        passed += p;
        failed += f;
    }
    if passed == 0 && failed == 0 {
        for line in output.lines().rev() {
            let (p, f) = count_line(line, failed_word);
            if p > 0 || f > 0 {
                return (p, f);
            }
        }
    }
    (passed, failed)
}

/// True when the test runner output indicates zero tests were collected/ran.
/// Matches pytest's "no tests ran" and "collected 0 items" messages.
pub(crate) fn is_no_tests_output(out: &str) -> bool {
    out.contains("no tests ran") || out.contains("collected 0 items")
}

pub(crate) fn push_failed_command(logs: &mut String, command: &str) {
    if !logs.ends_with('\n') {
        logs.push('\n');
    }
    logs.push_str(&format!(
        "[hkit HG-VERIFY-CHECK-FAILED] '{command}' failed\n"
    ));
}

/// Run all verify commands for the detected stacks.
pub(crate) fn run_stacks(
    repo_abs: &Path,
    stacks: &[String],
    pack_by_language: &HashMap<&str, &ActivePack>,
    harness_cfg: &Option<HarnessConfig>,
) -> Result<StackRun, String> {
    let mut all_ok = true;
    let mut total_passed: u64 = 0;
    let mut total_failed: u64 = 0;
    let mut logs = String::new();
    let mut cmds_ran: Vec<String> = Vec::new();
    let mut no_tests: Vec<String> = Vec::new();

    for stack in stacks {
        let Some(pack) = pack_by_language.get(stack.as_str()) else {
            return Err(format!("unknown stack '{stack}'"));
        };
        let work_dir = pack
            .work_dir_manifests
            .iter()
            .find_map(|m| find_manifest_dir(repo_abs, m))
            .unwrap_or_else(|| repo_abs.to_path_buf());
        let override_cmds = harness_cfg
            .as_ref()
            .and_then(|c| c.verify_commands.get(stack));
        let commands = override_cmds
            .map(Vec::as_slice)
            .unwrap_or(&pack.verify_commands);
        let needs_fmt = override_cmds.is_none()
            && !commands
                .iter()
                .any(|c| c.contains("fmt") || c.contains("format"));
        if needs_fmt {
            for fc in &pack.format_commands {
                cmds_ran.push(fc.clone());
                let (ok, out) = run_command_string(&work_dir, fc);
                logs.push_str(&out);
                all_ok &= ok;
                if !ok {
                    push_failed_command(&mut logs, fc);
                }
            }
        }
        for command in commands {
            cmds_ran.push(command.clone());
            let (ok, out) = run_command_string(&work_dir, command);
            logs.push_str(&out);
            let (p, f) = count_test_outcomes(&out, "failed");
            total_passed += p;
            total_failed += f;
            let is_no_tests_case = !ok && p == 0 && f == 0 && is_no_tests_output(&out);
            if !ok {
                all_ok = false;
                if is_no_tests_case {
                    no_tests.push(command.clone());
                } else if p == 0 && f == 0 {
                    total_failed += 1;
                }
            } else if pack.outcome_counting == OutcomeCounting::ExitCode && p == 0 && f == 0 {
                total_passed += 1;
            }
            if !ok && !is_no_tests_case {
                push_failed_command(&mut logs, command);
            }
        }
    }

    Ok(StackRun {
        ok: all_ok,
        passed: total_passed,
        failed: total_failed,
        no_tests,
        logs,
        cmds_ran,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn count_line_parses_passed_failed() {
        assert_eq!(count_line("6 passed, 1 failed", "failed"), (6, 1));
        assert_eq!(count_line("18 passed; 0 failed", "failed"), (18, 0));
        assert_eq!(count_line("7 passed, 1 error", "failed"), (7, 1));
        assert_eq!(count_line("7 passed, 1 errors", "failed"), (7, 1));
        assert_eq!(count_line("no numbers here", "failed"), (0, 0));
    }

    #[test]
    fn count_test_outcomes_prefers_cargo_style() {
        let cargo = "test result: ok. 6 passed; 0 failed; 0 ignored\ntest result: ok. 18 passed; 0 failed; 0 ignored";
        assert_eq!(count_test_outcomes(cargo, "failed"), (24, 0));
    }

    #[test]
    fn count_test_outcomes_fallbacks_to_pytest_summary() {
        let pytest = "=== 7 passed, 1 failed in 1.0s ===";
        assert_eq!(count_test_outcomes(pytest, "failed"), (7, 1));
    }

    #[test]
    fn is_no_tests_output_matches_pytest_no_tests() {
        assert!(is_no_tests_output("no tests ran in 0.00s"));
        assert!(is_no_tests_output("collected 0 items"));
        assert!(is_no_tests_output("collected 0 items / 1 error"));
        assert!(!is_no_tests_output("1 failed, 2 passed"));
        assert!(!is_no_tests_output("error: could not compile"));
        assert!(!is_no_tests_output("test result: ok. 0 passed; 0 failed"));
    }

    #[test]
    fn run_stacks_no_tests_output_adds_to_no_tests_not_failed(
    ) -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("hkit-stacks-no-tests-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)?;
        std::fs::write(
            dir.join("pyproject.toml"),
            "[project]\nname='x'\nversion='0.1.0'\n",
        )?;
        let script = dir.join("fake_pytest.sh");
        std::fs::write(&script, "#!/bin/sh\necho 'no tests ran in 0.00s'\nexit 5\n")?;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))?;

        let pack = ActivePack {
            language: "python".to_string(),
            extensions: [".py".to_string()].into_iter().collect(),
            verify_commands: vec![format!("sh {}", script.display())],
            suppression_markers: vec![],
            red_assertion_markers: vec![],
            manifests: vec![],
            format_commands: vec![],
            work_dir_manifests: vec!["pyproject.toml".to_string()],
            outcome_counting: OutcomeCounting::Parsed,
        };
        let mut map = HashMap::new();
        map.insert("python", &pack);
        let res = run_stacks(&dir, &["python".to_string()], &map, &None)?;
        assert!(!res.ok, "stack run should not be ok when command fails");
        assert_eq!(res.passed, 0);
        assert_eq!(
            res.failed, 0,
            "no-tests failure must not add synthetic failure"
        );
        assert_eq!(
            res.no_tests.len(),
            1,
            "command should be recorded in no_tests"
        );
        assert!(
            res.no_tests[0].contains("fake_pytest.sh"),
            "command should be the script path: {}",
            res.no_tests[0]
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn run_stacks_compile_error_still_adds_failure() -> Result<(), Box<dyn std::error::Error>> {
        let dir =
            std::env::temp_dir().join(format!("hkit-stacks-compile-err-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir)?;
        std::fs::write(
            dir.join("pyproject.toml"),
            "[project]\nname='x'\nversion='0.1.0'\n",
        )?;
        let script = dir.join("fake_compile.sh");
        std::fs::write(
            &script,
            "#!/bin/sh\necho 'error: could not compile'\nexit 1\n",
        )?;
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))?;

        let pack = ActivePack {
            language: "python".to_string(),
            extensions: [".py".to_string()].into_iter().collect(),
            verify_commands: vec![format!("sh {}", script.display())],
            suppression_markers: vec![],
            red_assertion_markers: vec![],
            manifests: vec![],
            format_commands: vec![],
            work_dir_manifests: vec!["pyproject.toml".to_string()],
            outcome_counting: OutcomeCounting::Parsed,
        };
        let mut map = HashMap::new();
        map.insert("python", &pack);
        let res = run_stacks(&dir, &["python".to_string()], &map, &None)?;
        assert!(!res.ok);
        assert_eq!(
            res.failed, 1,
            "compile error with 0/0 counts must add synthetic failure"
        );
        assert!(
            res.no_tests.is_empty(),
            "compile error must not go to no_tests"
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
