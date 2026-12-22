//! CLI output helpers: mode resolution, compact diagnostics, and fail-log persistence.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::OutputModeArg;
use hkit_core::{
    format_compact_status, format_verify_output_with_mode, infer_failure_hint, OutputMode,
};
use serde_json::Value;
use std::fs;
use std::path::Path;

const LAST_FAIL_LOG_REL: &str = ".storage/receipts/last-fail.log";

/// Resolve effective output mode (`--compact` / `HKIT_COMPACT` overrides `Normal` -> `Compact`).
pub(crate) fn resolve_output_mode(output: OutputModeArg, compact: bool) -> OutputMode {
    if compact && output != OutputModeArg::Json {
        OutputMode::Compact
    } else {
        output.into()
    }
}

/// Persist the full verification log so compact failures can stay small without losing debug info.
pub(crate) fn persist_fail_log(repo: &Path, raw_logs: &str) -> Option<String> {
    if raw_logs.trim().is_empty() {
        return None;
    }
    let path = repo.join(LAST_FAIL_LOG_REL);
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    fs::write(&path, raw_logs)
        .ok()
        .map(|()| LAST_FAIL_LOG_REL.to_string())
}

/// Print `hkit verify` result according to `OutputMode`, saving full failure logs when compact.
pub(crate) fn emit_verify_result(
    repo: &Path,
    mode: OutputMode,
    passed: bool,
    raw_logs: &str,
    receipt_hash: &str,
) {
    let persisted = if passed {
        None
    } else {
        persist_fail_log(repo, raw_logs)
    };
    // Normal mode also gets the pointer: its body may be truncated mid-log.
    let log_ref = persisted.as_deref();
    println!(
        "{}",
        format_verify_output_with_mode(mode, passed, raw_logs, receipt_hash, log_ref)
    );
}

/// Print an early verify gate failure (config/pack/no-stack) with a hint in compact/json modes.
pub(crate) fn emit_early_fail(mode: OutputMode, code: &str, detail: &str) {
    match mode {
        OutputMode::Normal => eprintln!("FAIL [{code}] {detail}"),
        OutputMode::Compact => {
            let hint = infer_failure_hint(code, detail);
            eprintln!("{}", format_compact_status(false, code, detail, hint));
        }
        OutputMode::Json => {
            let payload = serde_json::json!({
                "verdict": "FAIL",
                "code": code,
                "essential": detail,
                "hint": infer_failure_hint(code, detail),
            });
            eprintln!(
                "{}",
                serde_json::to_string(&payload).unwrap_or_else(|_| "{\"verdict\":\"FAIL\"}".into())
            );
        }
    }
}

/// Print `hkit doctor` result according to `OutputMode`.
pub(crate) fn emit_doctor_result(
    mode: OutputMode,
    overall_ok: bool,
    payload: &Value,
    cfg_err: Option<&str>,
    packs_ok: bool,
    invalid_packs: &[String],
) {
    match mode {
        OutputMode::Normal => {
            if let Ok(json) = serde_json::to_string_pretty(payload) {
                println!("{json}");
            }
        }
        OutputMode::Json => {
            if let Ok(json) = serde_json::to_string(payload) {
                println!("{json}");
            }
        }
        OutputMode::Compact => {
            if overall_ok {
                println!("ok");
                return;
            }
            let mut parts = Vec::new();
            if let Some(err) = cfg_err {
                parts.push(format!("harness.yaml: {err}"));
            }
            if !packs_ok {
                parts.push(format!("invalid packs: {}", invalid_packs.join(", ")));
            }
            let detail = parts.join("; ");
            let hint = if cfg_err.is_some() {
                "fix harness.yaml schema or run `hkit init`"
            } else {
                "fix invalid packs/*.json"
            };
            println!(
                "{}",
                format_compact_status(false, "doctor", &detail, Some(hint))
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Cli, Commands};
    use clap::Parser;
    use std::ffi::OsStr;
    use std::process::Command;

    #[test]
    fn global_compact_and_format_flags_have_no_clap_collisions() {
        use clap::CommandFactory;
        Cli::command().debug_assert();

        let a = Cli::try_parse_from(["hkit", "--compact", "doctor", "--repo", "."]);
        assert!(a.is_ok(), "global --compact before subcommand must parse");
        if let Ok(cli) = a {
            assert_eq!(
                resolve_output_mode(cli.output_mode, cli.compact),
                OutputMode::Compact
            );
        }

        let b = Cli::try_parse_from(["hkit", "verify", "--diff", "-q"]);
        assert!(b.is_ok(), "global -q after subcommand must parse");
        if let Ok(cli) = b {
            assert_eq!(
                resolve_output_mode(cli.output_mode, cli.compact),
                OutputMode::Compact
            );
        }

        let c = Cli::try_parse_from(["hkit", "--format", "json", "--compact", "doctor"]);
        assert!(c.is_ok());
        if let Ok(cli) = c {
            assert_eq!(
                resolve_output_mode(cli.output_mode, cli.compact),
                OutputMode::Json
            );
        }

        let d = Cli::try_parse_from([
            "hkit",
            "run",
            "start",
            "--agent",
            "opencode",
            "--worktree",
            ".",
            "--model",
            "m",
            "--output",
            "/tmp/run",
        ]);
        assert!(
            d.is_ok(),
            "run start --output path must not collide with global --format"
        );
    }

    #[test]
    fn emit_verify_result_normal_fail_persists_fail_log() {
        let dir = std::env::temp_dir().join(format!("hkit-output-normal-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        emit_verify_result(
            &dir,
            OutputMode::Normal,
            false,
            "cargo test failed\n",
            "blake3:x",
        );
        let saved = fs::read_to_string(dir.join(LAST_FAIL_LOG_REL)).unwrap_or_default();
        assert!(saved.contains("cargo test failed"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn persist_fail_log_writes_under_storage_receipts() {
        let dir = std::env::temp_dir().join(format!("hkit-output-test-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let log_ref = persist_fail_log(&dir, "error[E0308]: mismatch\n");
        assert_eq!(log_ref.as_deref(), Some(LAST_FAIL_LOG_REL));
        let saved = fs::read_to_string(dir.join(LAST_FAIL_LOG_REL)).unwrap_or_default();
        assert!(saved.contains("error[E0308]"));
        let _ = fs::remove_dir_all(&dir);
    }

    fn dispatch_args(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_string()).collect()
    }

    fn env_value<'a>(command: &'a Command, key: &str) -> Option<&'a OsStr> {
        command
            .get_envs()
            .find(|(name, _)| *name == OsStr::new(key))
            .and_then(|(_, value)| value)
    }

    #[test]
    fn external_subcommand_parses_and_clap_definition_is_valid() {
        use clap::CommandFactory;
        Cli::command().debug_assert();
        let parsed = Cli::try_parse_from(["hkit", "foo", "--bar"]);
        let args = match parsed {
            Ok(cli) => match cli.command {
                Commands::External(args) => args,
                _ => Vec::new(),
            },
            Err(_) => Vec::new(),
        };
        assert_eq!(
            args.len(),
            2,
            "external subcommand must capture trailing args"
        );
        assert_eq!(args[0], "foo");
        assert_eq!(args[1], "--bar");
    }

    #[test]
    fn dispatch_resolves_sibling_plugin_and_propagates_env() {
        let _guard = crate::tests::ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        std::env::remove_var("HKIT_DISPATCH_DEPTH");
        let dir = std::env::temp_dir().join(format!("hkit-dispatch-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        let plugin = dir.join("hkit-foo");
        let _ = fs::write(&plugin, "#!/bin/sh\nexit 0\n");
        let resolved = crate::dispatch(
            &dir.join("hkit"),
            &dir,
            &dispatch_args(&["foo", "--bar"]),
            OutputMode::Compact,
        );
        let command = match resolved {
            Ok(command) => command,
            Err(code) => {
                assert_eq!(code, 0, "sibling plugin must resolve");
                return;
            }
        };
        assert_eq!(command.get_program(), plugin.as_os_str());
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            vec![OsStr::new("--bar")]
        );
        assert_eq!(env_value(&command, "HKIT_COMPACT"), Some(OsStr::new("1")));
        assert_eq!(
            env_value(&command, "HKIT_OUTPUT"),
            Some(OsStr::new("compact"))
        );
        assert_eq!(env_value(&command, "HKIT_NO_WRAP"), Some(OsStr::new("1")));
        assert_eq!(
            env_value(&command, "HKIT_DISPATCH_DEPTH"),
            Some(OsStr::new("1"))
        );
        assert_eq!(env_value(&command, "HKIT_REPO"), Some(dir.as_os_str()));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn dispatch_rejects_path_traversal_before_spawn() {
        let result = crate::dispatch(
            Path::new("."),
            Path::new("."),
            &dispatch_args(&["/../x"]),
            OutputMode::Normal,
        );
        assert_eq!(
            result.err(),
            Some(2),
            "path traversal must be rejected with exit 2"
        );
    }

    #[test]
    fn dispatch_suggests_native_command_for_typo() {
        assert_eq!(crate::cli::suggest_typo("verfy").as_deref(), Some("verify"));
        let result = crate::dispatch(
            Path::new("."),
            Path::new("."),
            &dispatch_args(&["verfy"]),
            OutputMode::Normal,
        );
        assert_eq!(result.err(), Some(2), "typo must exit before plugin search");
    }

    #[test]
    fn dispatch_blocks_recursion_when_depth_is_one() {
        let _guard = crate::tests::ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        std::env::set_var("HKIT_DISPATCH_DEPTH", "1");
        let result = crate::dispatch(
            Path::new("."),
            Path::new("."),
            &dispatch_args(&["foo"]),
            OutputMode::Normal,
        );
        std::env::remove_var("HKIT_DISPATCH_DEPTH");
        assert_eq!(result.err(), Some(1), "recursion guard must be fail-closed");
    }

    #[test]
    fn dispatch_missing_plugin_returns_127() {
        let _guard = crate::tests::ENV_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        std::env::remove_var("HKIT_DISPATCH_DEPTH");
        let dir = std::env::temp_dir().join(format!("hkit-missing-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);
        let result = crate::dispatch(
            &dir.join("hkit"),
            &dir,
            &dispatch_args(&["missing-plugin-xyz"]),
            OutputMode::Normal,
        );
        assert_eq!(result.err(), Some(127), "missing plugin must exit 127");
        let _ = fs::remove_dir_all(&dir);
    }
}
