//! Verify layers: ETL conservation, UI/API static surface, Python verifiers.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::{collect_repo_source_files, run_cmd_in, LayerArg};
use clap::Args;
use hkit_core::{evaluate_etl_layer, evaluate_ui_api_surface, Decision, EtlLayerMetrics};
use serde_json::Value;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

/// Optional artifacts for the Wave 6 Python verifiers, parsed as one Clap group.
#[derive(Args, Default, Clone, Debug)]
pub(crate) struct LayerInputs {
    #[arg(long)]
    pub etl_baseline: Option<PathBuf>,
    #[arg(long)]
    pub etl_candidate: Option<PathBuf>,
    #[arg(long)]
    pub pk: Option<String>,
    #[arg(long)]
    pub manifest: Option<PathBuf>,
    #[arg(long)]
    pub ui_trace: Option<PathBuf>,
    #[arg(long)]
    pub ui_snapshot: Option<PathBuf>,
    #[arg(long)]
    pub ui_before: Option<PathBuf>,
    #[arg(long)]
    pub ui_after: Option<PathBuf>,
    #[arg(long)]
    pub ui_spec: Option<PathBuf>,
    #[arg(long)]
    pub judge: bool,
    #[arg(long)]
    pub offline: bool,
    #[arg(long)]
    pub api_baseline: Option<PathBuf>,
    #[arg(long)]
    pub api_candidate: Option<PathBuf>,
    #[arg(long)]
    pub spans_baseline: Option<PathBuf>,
    #[arg(long)]
    pub spans_candidate: Option<PathBuf>,
    #[arg(long)]
    pub cli_spec: Option<PathBuf>,
    #[arg(long)]
    pub task: Option<PathBuf>,
    #[arg(long)]
    pub contract_base: Option<String>,
}

/// Directories never scanned for manifests.
pub(crate) const SKIP_DIRS: &[&str] = &[
    ".git",
    "target",
    ".storage",
    ".venv",
    "node_modules",
    "__pycache__",
    ".claude",
    ".opencode",
    ".pi",
];

/// Shared fail-closed ETL manifest diagnostic.
const HG_ETL_MISSING: &str = "\n[HG-LAYER-ETL-MANIFEST] manifest.json missing or unreadable\n";

/// Locate a manifest at the repo root or in a 1-level subdirectory, preferring `data-ml`.
pub(crate) fn find_manifest_dir(repo: &Path, manifest: &str) -> Option<PathBuf> {
    if repo.join("data-ml").join(manifest).exists() {
        return Some(repo.join("data-ml"));
    }
    if repo.join(manifest).exists() {
        return Some(repo.to_path_buf());
    }
    let mut dirs: Vec<PathBuf> = fs::read_dir(repo)
        .map(|rd| rd.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    dirs.sort();
    dirs.into_iter().find(|dir| {
        let name = dir.file_name().and_then(|n| n.to_str()).unwrap_or_default();
        dir.is_dir() && !SKIP_DIRS.contains(&name) && dir.join(manifest).exists()
    })
}

/// True when `docs/tasks/` or any `docs/apps/<app>/tasks/` is a directory.
fn carries_task_briefs(repo: &Path) -> bool {
    repo.join("docs/tasks").is_dir()
        || fs::read_dir(repo.join("docs/apps"))
            .is_ok_and(|apps| apps.flatten().any(|app| app.path().join("tasks").is_dir()))
}

/// Layer checks plus the structured contract findings for JSON output.
pub(crate) struct LayerOutcome {
    pub ok: bool,
    pub log: String,
    pub contract_findings: Vec<hkit_core::contract::ContractFinding>,
}

/// Check ETL + UI/API layers; fails closed on missing/inconsistent ETL artifacts.
pub(crate) fn check_layers(repo: &Path, layer: LayerArg, opts: &LayerInputs) -> (bool, String) {
    let outcome = check_layers_detailed(repo, layer, opts);
    (outcome.ok, outcome.log)
}

/// Same checks as `check_layers`, also returning structured contract findings.
pub(crate) fn check_layers_detailed(
    repo: &Path,
    layer: LayerArg,
    opts: &LayerInputs,
) -> LayerOutcome {
    let mut ok = true;
    let mut logs = String::new();
    let mut contract_findings = Vec::new();
    let cwd = std::env::current_dir().unwrap_or_else(|_| repo.to_path_buf());
    // A repo adopts the contract layer into `all` by carrying task briefs.
    if layer == LayerArg::Contract || (layer == LayerArg::All && carries_task_briefs(repo)) {
        let (contract_ok, findings) = crate::contract::collect_contract_findings(repo, opts);
        logs.push_str(&crate::contract::format_contract_findings(&findings));
        contract_findings = findings;
        ok &= contract_ok;
    }
    if matches!(layer, LayerArg::All | LayerArg::Etl) {
        let (etl_ok, etl_log) = check_etl_conservation(repo, layer);
        ok &= etl_ok;
        logs.push_str(&etl_log);
        if let Some((py_ok, py_log)) = run_etl_verifier(repo, &cwd, opts) {
            ok &= py_ok;
            logs.push_str(&py_log);
        }
    }
    if matches!(layer, LayerArg::All | LayerArg::Api | LayerArg::Ui) {
        let api_layer = matches!(layer, LayerArg::All | LayerArg::Api);
        for path in collect_repo_source_files(repo) {
            let s_path = path.to_string_lossy();
            let ext = s_path.rsplit('.').next().unwrap_or_default();
            let is_surface = matches!(ext, "ts" | "tsx" | "html" | "jsx")
                || (api_layer && matches!(ext, "py" | "rs"));
            if !is_surface || s_path.contains("test_") || s_path.contains("/tests/") {
                continue;
            }
            if let Ok(mut content) = fs::read_to_string(&path) {
                if let Some(idx) = content.find("#[cfg(test)]") {
                    content.truncate(idx);
                }
                let is_code = matches!(ext, "rs" | "py");
                let pieces: Vec<&str> = if is_code {
                    // Secret-bearing literals only, so detector source never self-trips.
                    content
                        .lines()
                        .flat_map(|line| line.split(['"', '\'']).skip(1).step_by(2))
                        .filter(|literal| has_secret_marker(literal))
                        .collect()
                } else {
                    vec![content.as_str()]
                };
                for piece in pieces {
                    let dec = evaluate_ui_api_surface(piece);
                    if dec.decision == Decision::Deny {
                        ok = false;
                        logs.push_str(&format!(
                            "\n[{}] {} in {}\n",
                            dec.rule_id,
                            dec.reason,
                            path.display()
                        ));
                        break;
                    }
                }
            }
        }
        if layer != LayerArg::Api {
            if let Some((py_ok, py_log)) = run_ui_verifier(repo, &cwd, opts) {
                ok &= py_ok;
                logs.push_str(&py_log);
            }
        }
        if layer != LayerArg::Ui {
            if let Some((py_ok, py_log)) = run_api_verifier(repo, &cwd, opts) {
                ok &= py_ok;
                logs.push_str(&py_log);
            }
        }
    }
    if matches!(layer, LayerArg::Cli) || (layer == LayerArg::All && opts.cli_spec.is_some()) {
        if let Some((py_ok, py_log)) = run_cli_verifier(repo, &cwd, opts) {
            ok &= py_ok;
            logs.push_str(&py_log);
        }
    }
    LayerOutcome {
        ok,
        log: logs,
        contract_findings,
    }
}

/// Legacy ETL conservation check over the medallion artifacts.
fn check_etl_conservation(repo: &Path, layer: LayerArg) -> (bool, String) {
    let manifest_p = repo.join(".storage/medallion/manifest.json");
    let silver_p = repo.join(".storage/medallion/silver/records.parquet");
    let quar_p = repo.join(".storage/medallion/silver/quarantine.parquet");
    let etl_present = manifest_p.exists() || silver_p.exists() || quar_p.exists();
    if !(etl_present || layer == LayerArg::Etl) {
        return (true, String::new());
    }
    let manifest = fs::read_to_string(&manifest_p)
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok());
    let Some(manifest) = manifest else {
        return (false, HG_ETL_MISSING.to_string());
    };
    let bronze = manifest.get("bronze_ingested").and_then(Value::as_u64);
    let Some(bronze_ingested) = bronze.filter(|_| silver_p.exists() && quar_p.exists()) else {
        return (false, HG_ETL_MISSING.to_string());
    };
    let py_dir = find_manifest_dir(repo, "pyproject.toml").unwrap_or_else(|| repo.to_path_buf());
    let silver_arg = silver_p.to_string_lossy().into_owned();
    let quar_arg = quar_p.to_string_lossy().into_owned();
    let args = [
        "conservation",
        "--silver",
        silver_arg.as_str(),
        "--quarantine",
        quar_arg.as_str(),
        "--json",
    ];
    let (bin, prefix) = match resolve_data_runner("hkit_data.verify_etl") {
        Some(resolved) => resolved,
        None => (
            "uv".to_string(),
            vec!["run".to_string(), "hkit-verify-etl".to_string()],
        ),
    };
    let mut argv: Vec<&str> = prefix.iter().map(String::as_str).collect();
    argv.extend(args);
    let (py_ok, py_out) = run_cmd_in(&py_dir, &bin, &argv);
    evaluate_conservation_output(bronze_ingested, py_ok, &py_out)
}

/// Pure fail-closed evaluation of `hkit-verify-etl conservation --json` output.
fn evaluate_conservation_output(bronze_ingested: u64, py_ok: bool, py_out: &str) -> (bool, String) {
    let Some(val) = py_out
        .lines()
        .rev()
        .find_map(|line| serde_json::from_str::<Value>(line.trim()).ok())
    else {
        return (
            false,
            "\n[HG-LAYER-ETL-PARSE] failed to parse ETL metrics JSON\n".to_string(),
        );
    };
    let metrics = EtlLayerMetrics {
        bronze_rows: bronze_ingested,
        silver_rows: val.get("silver_rows").and_then(Value::as_u64).unwrap_or(0),
        quarantine_rows: val
            .get("quarantine_rows")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        unredacted_leaks: val.get("leaks").and_then(Value::as_u64).unwrap_or(0),
        max_quarantine_bps: 100,
    };
    let dec = evaluate_etl_layer(&metrics);
    if dec.decision == Decision::Deny {
        return (false, format!("\n[{}] {}\n", dec.rule_id, dec.reason));
    }
    if !py_ok {
        return (
            false,
            "\n[HG-LAYER-ETL-EXIT] hkit-verify-etl conservation exited non-zero\n".to_string(),
        );
    }
    (true, String::new())
}

/// Cheap prefilter so only secret-bearing source literals reach surface checks.
fn has_secret_marker(text: &str) -> bool {
    let lower = text.to_ascii_lowercase();
    ["sk-", "ghp_", "bearer ", "token="]
        .iter()
        .any(|marker| lower.contains(marker))
}

/// Append `--flag <absolute path>` to a verifier argument list.
fn push_path_arg(args: &mut Vec<String>, flag: &str, value: &Path, cwd: &Path) {
    let path = if value.is_absolute() {
        value.to_path_buf()
    } else {
        cwd.join(value)
    };
    args.push(flag.to_string());
    args.push(path.to_string_lossy().into_owned());
}

/// Env override naming an explicit interpreter for `hkit_data` verifier modules.
const DATA_PYTHON_ENV: &str = "HKIT_DATA_PYTHON";

/// Map `hkit_data.verify_cli` to its uv-tool console script `hkit-verify-cli`.
fn verifier_tool_bin(module: &str) -> Option<String> {
    module
        .strip_prefix("hkit_data.verify_")
        .map(|m| format!("hkit-verify-{}", m.replace('_', "-")))
}

/// Candidate interpreters of the `hkit-data` uv tool environment.
fn uv_tool_pythons() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::new();
    if let Some(dir) = env::var_os("UV_TOOL_DIR") {
        dirs.push(PathBuf::from(dir));
    }
    if let Some(xdg) = env::var_os("XDG_DATA_HOME") {
        dirs.push(PathBuf::from(xdg).join("uv/tools"));
    }
    if let Some(home) = env::var_os("HOME") {
        let home = PathBuf::from(home);
        dirs.push(home.join(".local/share/uv/tools"));
        dirs.push(home.join("Library/Application Support/uv/tools"));
    }
    dirs.into_iter()
        .map(|d| d.join("hkit-data"))
        .flat_map(|t| [t.join("bin/python"), t.join("Scripts/python.exe")])
        .collect()
}

/// Resolve how to run a `hkit_data` verifier module so a target repo's own
/// `.venv` (which lacks `hkit_data`) is never used. Priority: `HKIT_DATA_PYTHON`
/// override, then the `hkit-verify-*` console script (sibling of the running
/// binary, then PATH), then the `hkit-data` uv-tool interpreter. `None` falls
/// back to `uv run python -m <module>` in the project dir.
fn resolve_data_runner(module: &str) -> Option<(String, Vec<String>)> {
    if let Some(py) = env::var_os(DATA_PYTHON_ENV).filter(|v| !v.is_empty()) {
        return Some((
            PathBuf::from(py).to_string_lossy().into_owned(),
            vec!["-m".to_string(), module.to_string()],
        ));
    }
    if let Some(bin) = verifier_tool_bin(module).and_then(|b| crate::installed_py_tool(&b)) {
        return Some((bin.to_string_lossy().into_owned(), Vec::new()));
    }
    uv_tool_pythons()
        .into_iter()
        .find(|py| py.is_file())
        .map(|py| {
            (
                py.to_string_lossy().into_owned(),
                vec!["-m".to_string(), module.to_string()],
            )
        })
}

/// Run one Python verifier module, writing a run report. Returns the command
/// actually used (`bin` + `prefix`) so callers can fail with a clear message.
fn run_python_verifier(
    repo: &Path,
    cwd: &Path,
    module: &str,
    out_name: &str,
    mut args: Vec<String>,
) -> (bool, String) {
    let py_dir = find_manifest_dir(repo, "pyproject.toml").unwrap_or_else(|| repo.to_path_buf());
    let out = repo.join(".storage/verify/runs").join(out_name);
    push_path_arg(&mut args, "--out", &out, cwd);
    push_path_arg(&mut args, "--repo", repo, cwd);
    let (bin, prefix) = match resolve_data_runner(module) {
        Some(resolved) => resolved,
        None => (
            "uv".to_string(),
            vec![
                "run".to_string(),
                "python".to_string(),
                "-m".to_string(),
                module.to_string(),
            ],
        ),
    };
    let mut argv: Vec<&str> = prefix.iter().map(String::as_str).collect();
    argv.extend(args.iter().map(String::as_str));
    let (ok, mut log) = run_cmd_in(&py_dir, &bin, &argv);
    if !ok && log.trim().is_empty() {
        log = format!("\n[HG-LAYER-VERIFY-EXIT] {module} exited non-zero via {bin}\n");
    }
    (ok, log)
}

/// `verify_etl` dispatch, gated on either side of the baseline/candidate pair.
fn run_etl_verifier(repo: &Path, cwd: &Path, opts: &LayerInputs) -> Option<(bool, String)> {
    let baseline = opts.etl_baseline.as_deref();
    let candidate = opts.etl_candidate.as_deref();
    if baseline.is_none() && candidate.is_none() {
        return None;
    }
    let mut args = Vec::new();
    if let Some(p) = baseline {
        push_path_arg(&mut args, "--baseline", p, cwd);
    }
    if let Some(p) = candidate {
        push_path_arg(&mut args, "--candidate", p, cwd);
    }
    if let Some(pk) = &opts.pk {
        args.push("--pk".to_string());
        args.push(pk.clone());
    }
    if let Some(p) = opts.manifest.as_deref() {
        push_path_arg(&mut args, "--manifest", p, cwd);
    }
    Some(run_python_verifier(
        repo,
        cwd,
        "hkit_data.verify_etl",
        "cli-etl.json",
        args,
    ))
}

/// Build `verify_ui` arguments, gated on any UI input artifact.
fn ui_verifier_args(opts: &LayerInputs, cwd: &Path) -> Option<Vec<String>> {
    let inputs = [
        (opts.ui_trace.as_deref(), "--trace"),
        (opts.ui_snapshot.as_deref(), "--snapshot"),
        (opts.ui_before.as_deref(), "--before"),
        (opts.ui_after.as_deref(), "--after"),
    ];
    if inputs.iter().all(|(p, _)| p.is_none()) {
        return None;
    }
    let mut args = Vec::new();
    for (path, flag) in inputs {
        if let Some(p) = path {
            push_path_arg(&mut args, flag, p, cwd);
        }
    }
    if let Some(p) = opts.ui_spec.as_deref() {
        push_path_arg(&mut args, "--spec", p, cwd);
    }
    if opts.judge {
        args.push("--judge".to_string());
    }
    if opts.offline {
        args.push("--offline".to_string());
    }
    Some(args)
}

/// `verify_ui` dispatch, gated on any UI input artifact.
fn run_ui_verifier(repo: &Path, cwd: &Path, opts: &LayerInputs) -> Option<(bool, String)> {
    let args = ui_verifier_args(opts, cwd)?;
    Some(run_python_verifier(
        repo,
        cwd,
        "hkit_data.verify_ui",
        "cli-ui.json",
        args,
    ))
}

/// `verify_api` dispatch, gated on any OpenAPI or span artifact.
fn run_api_verifier(repo: &Path, cwd: &Path, opts: &LayerInputs) -> Option<(bool, String)> {
    let inputs = [
        (opts.api_baseline.as_deref(), "--openapi-baseline"),
        (opts.api_candidate.as_deref(), "--openapi-candidate"),
        (opts.spans_baseline.as_deref(), "--spans-baseline"),
        (opts.spans_candidate.as_deref(), "--spans-candidate"),
    ];
    if inputs.iter().all(|(p, _)| p.is_none()) {
        return None;
    }
    let mut args = Vec::new();
    for (path, flag) in inputs {
        if let Some(p) = path {
            push_path_arg(&mut args, flag, p, cwd);
        }
    }
    Some(run_python_verifier(
        repo,
        cwd,
        "hkit_data.verify_api",
        "cli-api.json",
        args,
    ))
}

/// `verify_cli` dispatch, gated on a spec with CLI probes.
fn run_cli_verifier(repo: &Path, cwd: &Path, opts: &LayerInputs) -> Option<(bool, String)> {
    let mut args = Vec::new();
    push_path_arg(&mut args, "--spec", opts.cli_spec.as_deref()?, cwd);
    Some(run_python_verifier(
        repo,
        cwd,
        "hkit_data.verify_cli",
        "cli-cli.json",
        args,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn conservation_output_fail_closes_on_leak_mismatch_exit_and_bad_json() {
        let clean = r#"{"silver_rows":498,"quarantine_rows":2,"leaks":0}"#;
        assert_eq!(
            evaluate_conservation_output(500, true, clean),
            (true, String::new())
        );
        let (ok, log) = evaluate_conservation_output(
            500,
            true,
            r#"{"silver_rows":498,"quarantine_rows":2,"leaks":1}"#,
        );
        assert!(!ok);
        assert!(log.contains("HG-LAYER-ETL-LEAK"));
        let (ok, log) = evaluate_conservation_output(
            500,
            true,
            r#"{"silver_rows":497,"quarantine_rows":2,"leaks":0}"#,
        );
        assert!(!ok);
        assert!(log.contains("HG-LAYER-ETL-CONSERVATION"));
        let (ok, log) = evaluate_conservation_output(500, true, "not json");
        assert!(!ok);
        assert!(log.contains("HG-LAYER-ETL-PARSE"));
        let (ok, log) = evaluate_conservation_output(500, false, clean);
        assert!(!ok);
        assert!(log.contains("HG-LAYER-ETL-EXIT"));
    }

    #[test]
    fn check_etl_conservation_fails_closed_on_invalid_artifacts() {
        let dir = std::env::temp_dir().join(format!("hkit-layers-etl-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let silver = dir.join(".storage/medallion/silver");
        let _ = fs::create_dir_all(&silver);
        let _ = fs::write(
            dir.join(".storage/medallion/manifest.json"),
            r#"{"bronze_ingested":500}"#,
        );
        let _ = fs::write(silver.join("records.parquet"), "not a parquet");
        let _ = fs::write(silver.join("quarantine.parquet"), "not a parquet");
        let (ok, log) = check_etl_conservation(&dir, LayerArg::Etl);
        assert!(!ok);
        assert!(log.contains("HG-LAYER-ETL-"));
        let _ = fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
#[path = "layers_tests.rs"]
mod layers_tests;
