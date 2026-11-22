//! Verify layers: ETL conservation, UI/API static surface, Python verifiers.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use crate::{collect_repo_source_files, run_cmd_in, LayerArg};
use clap::Args;
use hkit_core::{evaluate_etl_layer, evaluate_ui_api_surface, Decision, EtlLayerMetrics};
use serde_json::Value;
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
}

/// Directories never scanned for manifests.
const SKIP_DIRS: &[&str] = &[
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

/// Check ETL + UI/API layers; fails closed on missing/inconsistent ETL artifacts.
pub(crate) fn check_layers(repo: &Path, layer: LayerArg, opts: &LayerInputs) -> (bool, String) {
    let mut ok = true;
    let mut logs = String::new();
    let cwd = std::env::current_dir().unwrap_or_else(|_| repo.to_path_buf());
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
    (ok, logs)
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
    let silver_lit = silver_p
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('\'', "\\'");
    let quar_lit = quar_p
        .to_string_lossy()
        .replace('\\', "\\\\")
        .replace('\'', "\\'");
    let script = format!(
        "import json, duckdb; from hkit_data.medallion import _contains_unredacted_secret; c=duckdb.connect(); s=c.execute(\"SELECT COUNT(*) FROM read_parquet('{silver_lit}')\").fetchone()[0]; q=c.execute(\"SELECT COUNT(*) FROM read_parquet('{quar_lit}')\").fetchone()[0]; l1=sum(1 for (r,) in c.execute(\"SELECT content_redacted FROM read_parquet('{silver_lit}')\").fetchall() if _contains_unredacted_secret(r)); l2=sum(1 for (r,) in c.execute(\"SELECT raw_excerpt_redacted FROM read_parquet('{quar_lit}')\").fetchall() if _contains_unredacted_secret(r)); print(json.dumps({{'s':s,'q':q,'leaks':l1+l2}}))"
    );
    let (py_ok, py_out) = run_cmd_in(&py_dir, "uv", &["run", "python", "-c", &script]);
    if py_ok {
        if let Some(val) = py_out
            .lines()
            .rev()
            .find_map(|l| serde_json::from_str::<Value>(l.trim()).ok())
        {
            let metrics = EtlLayerMetrics {
                bronze_rows: bronze_ingested,
                silver_rows: val.get("s").and_then(Value::as_u64).unwrap_or(0),
                quarantine_rows: val.get("q").and_then(Value::as_u64).unwrap_or(0),
                unredacted_leaks: val.get("leaks").and_then(Value::as_u64).unwrap_or(0),
                max_quarantine_bps: 100,
            };
            let dec = evaluate_etl_layer(&metrics);
            if dec.decision == Decision::Deny {
                return (false, format!("\n[{}] {}\n", dec.rule_id, dec.reason));
            }
            return (true, String::new());
        }
        return (
            false,
            "\n[HG-LAYER-ETL-PARSE] failed to parse ETL metrics JSON\n".to_string(),
        );
    }
    (false, py_out)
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

/// Run one Python verifier module from the Python project dir, writing a run report.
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
    let mut argv: Vec<&str> = vec!["run", "python", "-m", module];
    argv.extend(args.iter().map(String::as_str));
    let (ok, mut log) = run_cmd_in(&py_dir, "uv", &argv);
    if !ok && log.trim().is_empty() {
        log = format!("\n[HG-LAYER-VERIFY-EXIT] {module} exited non-zero\n");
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

/// `verify_ui` dispatch, gated on any UI input artifact.
fn run_ui_verifier(repo: &Path, cwd: &Path, opts: &LayerInputs) -> Option<(bool, String)> {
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
    if opts.judge {
        args.push("--judge".to_string());
    }
    if opts.offline {
        args.push("--offline".to_string());
    }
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
